"""Single-channel Gemini Task-mode transport and durable per-request journal."""

from __future__ import annotations

import asyncio
import json
import os
import re
import time
from contextlib import asynccontextmanager
from pathlib import Path

MCP_ROOT = Path("D:/agent/mcp/gemini-web-mcp")
MCP_PYTHON = MCP_ROOT / ".venv/Scripts/python.exe"
MCP_CONFIG_PATH = Path.home() / ".gemini/config/mcp_config.json"
DRIVE_ENV_KEYS = ("GEMINI_MCP_DRIVE_REMOTE", "GEMINI_MCP_DRIVE_MODE", "GEMINI_MCP_DRIVE_PUBLIC_LINKS")
ACTIVE = {"queued", "running"}
TRANSIENT_BACKOFF = (10, 20, 35)
RATE_LIMIT_BACKOFF = (120, 240)
CONCURRENT_POLL_SLEEP = 1.0
UPLOAD_RATE_LIMIT_RE = re.compile(r"UPLOAD_RATE_LIMITED|BardErrorInfo\s*1095|ProcessFile\s+RESOURCE_EXHAUSTED", re.I)
TRANSIENT_UI_RE = re.compile(
    r"Could not find the ['\"].*mode toggle|Could not locate file upload input|"
    r"MODEL_PICKER_UNAVAILABLE:|INCOMPLETE_JSON_RESPONSE:|"
    r"UPLOAD_FAILED:|TASK_NOT_STARTED:|Timeout \d+ms exceeded|Target .* closed|Execution context was destroyed|"
    r"net::ERR_|Page\.goto|Navigation failed|Connection reset|temporarily unavailable",
    re.I,
)


class GeminiError(RuntimeError):
    pass


class GeminiBlockedError(GeminiError):
    pass


def write_json(path, value):
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    temporary.replace(path)


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def error_message(data):
    error = data.get("error") or {}
    if not isinstance(error, dict):
        return str(error)
    return error.get("message") or data.get("message") or str(data.get("status"))


def check_blocked(data):
    error = data.get("error") or {}
    if not isinstance(error, dict):
        error = {"message": str(error)}
    kind = str(error.get("type") or error.get("code") or "").lower()
    auth = re.search(
        r"\b(?:401|403)\b|(?:quota|credits?|usage limit) (?:exceeded|exhausted|reached)|额度耗尽|authenticat\w* (?:failed|required)|"
        r"unauthenticated|unauthorized|session expired|not logged in|"
        r"cannot decrypt stored credentials|cookies (?:are )?(?:invalid|expired)",
        str(error.get("message") or data.get("message") or ""), re.I,
    )
    if (data.get("blocked") is True or data.get("status") == "blocked"
        or any(str(row.get(k)) in {"401", "403"} for row in (data, error)
               for k in ("status", "code", "http_status", "status_code"))
        or any(win["remaining"] in (0, "0") for win in credit_snapshot(data).values())
        or error.get("blocked") is True or auth or kind in {
            "quota_exceeded", "credits_exhausted", "usage_exhausted",
            "auth_failed", "not_logged_in", "unauthenticated", "unauthorized",
            "usage_limit", "ip_blocked", "account_restricted",
        }):
        raise GeminiBlockedError(error_message(data))


def credit_snapshot(data):
    usage = data.get("usage_info") or {}
    return {
        key: {"remaining": win.get("remaining_credits"), "reset_at": win.get("reset_at")}
        for key in ("current_5h", "weekly")
        if isinstance(win := usage.get(key), dict)
    }


def credit_delta(before, after):
    delta = {}
    for name in before.keys() & after.keys():
        first, last = before[name], after[name]
        if (first["reset_at"] and first["reset_at"] == last["reset_at"]
            and type(first["remaining"]) in (int, float)
            and type(last["remaining"]) in (int, float)
            and first["remaining"] >= last["remaining"]):
            delta[name] = first["remaining"] - last["remaining"]
    return delta


def continuation_error(data):
    return data.get("status") == "failed" and bool(re.search(
        r"conversation|thread|续传|会话|Could not locate file upload input", error_message(data), re.I,
    ))


def upload_rate_limited(data):
    if data.get("status") != "failed":
        return False
    error = data.get("error") or {}
    if data.get("blocked") is True or error.get("blocked") is True:
        return False
    return bool(UPLOAD_RATE_LIMIT_RE.search(error_message(data)))


def transient_transport_error(data):
    if data.get("status") != "failed":
        return False
    error = data.get("error") or {}
    if data.get("blocked") is True or error.get("blocked") is True:
        return False
    if upload_rate_limited(data):
        return False
    return bool(TRANSIENT_UI_RE.search(error_message(data)))


def _load_mcp_config_env(config_path: Path | None = None) -> dict[str, str]:
    """Fail-safe reader for mcp_config.json -> mcpServers['gemini-web']['env']."""
    raw_path = config_path
    if raw_path is None:
        override = (os.environ.get("PNG2SVG_MCP_CONFIG") or "").strip()
        raw_path = Path(override) if override else MCP_CONFIG_PATH
    try:
        data = json.loads(Path(raw_path).read_text(encoding="utf-8-sig"))
        env_map = ((data.get("mcpServers") or {}).get("gemini-web") or {}).get("env") or {}
        if isinstance(env_map, dict):
            return {str(k): str(v) for k, v in env_map.items() if v is not None}
    except (OSError, ValueError, TypeError, AttributeError):
        pass
    return {}


def effective_drive_mode(env: dict[str, str]) -> str:
    """Resolve effective Drive mode matching gemini_web_mcp.config._normalize_drive_mode."""
    remote = (env.get("GEMINI_MCP_DRIVE_REMOTE") or "").strip()
    if not remote:
        return "off"
    raw = (env.get("GEMINI_MCP_DRIVE_MODE") or "").strip().lower()
    if raw in {"off", "auto", "always"}:
        return raw
    return "auto"


def resolve_mcp_env(
    base_env: dict[str, str] | None = None,
    *,
    workers: int = 1,
    output_dir: Path,
    input_roots,
    mcp_config_path: Path | None = None,
) -> tuple[dict[str, str], str]:
    """Build subprocess env for gemini-web-mcp, inheriting Drive settings with mcp_config fallback."""
    workers = max(1, int(workers))
    env = dict(os.environ if base_env is None else base_env)
    cfg_env = _load_mcp_config_env(mcp_config_path)
    for key in DRIVE_ENV_KEYS:
        if not (env.get(key) or "").strip():
            cfg_val = (cfg_env.get(key) or "").strip()
            if cfg_val:
                env[key] = cfg_val
    drive_mode = effective_drive_mode(env)
    if not (env.get("GEMINI_MCP_PROXY") or "").strip():
        env["GEMINI_MCP_PROXY"] = (cfg_env.get("GEMINI_MCP_PROXY") or "").strip() or "http://127.0.0.1:7890"
    if not (env.get("GEMINI_MCP_MIN_INTERVAL") or "").strip():
        if drive_mode in {"auto", "always"}:
            env["GEMINI_MCP_MIN_INTERVAL"] = "7.0"
        else:
            env["GEMINI_MCP_MIN_INTERVAL"] = "20.0" if workers > 1 else "12.0"
    if not (env.get("GEMINI_MCP_LOG_LEVEL") or "").strip():
        env["GEMINI_MCP_LOG_LEVEL"] = "INFO"
    env.update(
        GEMINI_MCP_WORKERS=str(workers),
        GEMINI_MCP_OUTPUT_DIR=str(output_dir),
        GEMINI_MCP_ALLOWED_INPUT_ROOTS=os.pathsep.join(map(str, sorted(input_roots))),
        GEMINI_MCP_ALLOWED_OUTPUT_ROOTS=str(output_dir),
        PYTHONUTF8="1",
        PYTHONDONTWRITEBYTECODE="1",
    )
    return env, drive_mode


class GeminiClient:
    def __init__(self, session, output_dir, *, workers=1, drive_mode="off"):
        self.session = session
        self.output_dir = output_dir
        self.workers = max(1, int(workers))
        self.drive_mode = (drive_mode or "off").strip().lower()
        self.drive_enabled = self.drive_mode in {"auto", "always"}
        self.credits = {}
        self._rpc_lock = asyncio.Lock()
        self._rl_lock = asyncio.Lock()
        self._rate_limit_until = 0.0
        self._next_upload_at = 0.0
        self._upload_spacing = 20.0 if self.workers > 1 else 0.0
        self._blocked_error = None

    def _uses_local_upload(self, files, upload_mode=None) -> bool:
        if not files:
            return False
        mode = (upload_mode or "").strip().lower()
        if mode == "drive":
            return False
        if mode != "local" and self.drive_mode == "always":
            return False
        return True

    async def call(self, name, arguments):
        if self.workers > 1:
            async with self._rpc_lock:
                if self._blocked_error is not None:
                    raise self._blocked_error
                result = await self.session.call_tool(name, arguments)
        else:
            result = await self.session.call_tool(name, arguments)
        data = getattr(result, "structured_content", None)
        if not isinstance(data, dict):
            chunks = [part.text for part in result.content if part.type == "text"]
            try:
                data = json.loads(chunks[0])
            except (IndexError, ValueError):
                data = {"status": "failed", "error": {"message": "\n".join(chunks)}}
        if not isinstance(data, dict):
            raise GeminiError("MCP response is not a JSON object")
        return data

    def _record_and_check_blocked(self, data):
        try:
            check_blocked(data)
        except GeminiBlockedError as exc:
            self._blocked_error = exc
            raise

    async def _wait_rate_limit_window(self, has_files=False, *, local_upload=None, respect_cooldown=None):
        use_local = bool(has_files) if local_upload is None else bool(local_upload)
        wait_rl = use_local if respect_cooldown is None else bool(respect_cooldown)
        target = 0.0
        if use_local and self.workers > 1 and self._upload_spacing > 0:
            async with self._rl_lock:
                now = time.monotonic()
                target = max(now, self._rate_limit_until, self._next_upload_at)
                self._next_upload_at = target + self._upload_spacing
        while True:
            if self._blocked_error is not None:
                raise self._blocked_error
            now = time.monotonic()
            until = max(self._rate_limit_until, target) if wait_rl else target
            remaining = until - now
            if remaining <= 0:
                return
            await asyncio.sleep(min(remaining, 2.0))

    async def list_models(self):
        data = await self.call("gemini_list_task_models", {"refresh": False})
        self._record_and_check_blocked(data)
        if data.get("status") != "succeeded" or data.get("usable") is not True:
            raise GeminiError(f"Gemini account/model preflight failed: {error_message(data)}")
        self.credits = credit_snapshot(data)
        return data

    async def run_task(
        self,
        prompt,
        files,
        model,
        conversation_id=None,
        *,
        pending_path,
        wait_seconds=90,
        upload_mode: str | None = None,
        _attempt=0,
        _rl_attempt=0,
    ):
        if self._blocked_error is not None:
            raise self._blocked_error
        # Keep checkpoint request equality schema free of wire-only kwargs (upload_mode)
        # so pre-existing checkpoints remain resumable.
        request = {
            "prompt": prompt, "files": [str(path) for path in files], "model": model,
            "conversation_id": conversation_id, "output_dir": str(self.output_dir),
        }
        local_upload = self._uses_local_upload(files, upload_mode)
        resumed = pending_path.exists()
        if resumed:
            journal = read_json(pending_path)
            if journal["request"] != request:
                raise GeminiError(f"Checkpoint request differs: {pending_path}")
        else:
            await self._wait_rate_limit_window(
                has_files=bool(files),
                local_upload=local_upload,
                respect_cooldown=local_upload,
            )
            if self._blocked_error is not None:
                raise self._blocked_error
            journal = {"request": request, "started": time.time(), "credit_before": dict(self.credits)}
            # A short submit wait returns the task ID before the expensive generation.
            wire_request = request | {"wait_seconds": 0}
            if upload_mode is not None:
                wire_request["upload_mode"] = upload_mode
            data = await self.call("gemini_run_task", wire_request)
            journal["response"] = data
            write_json(pending_path, journal)

        data = journal["response"]
        self._record_and_check_blocked(data)
        while data.get("status") in ACTIVE:
            if self._blocked_error is not None:
                raise self._blocked_error
            task_id = data.get("task_id")
            if not task_id:
                raise GeminiError("Pending Gemini response has no task_id")
            poll_wait = 0 if self.workers > 1 else wait_seconds
            polled = await self.call("gemini_task_result", {"task_id": task_id, "wait_seconds": poll_wait})
            if re.search(r"unknown task_id", error_message(polled), re.I):
                self._record_and_check_blocked(polled)
                if not resumed:
                    raise GeminiError(f"MCP lost a task from this session: {task_id}")
                # Task records are process-local in this MCP release. A dead
                # server cannot recover an in-flight result. Preserve its ID.
                archive = pending_path.with_suffix(f".{time.time_ns()}.orphaned.json")
                pending_path.replace(archive)
                print(f"  MCP restarted and lost {task_id}; resubmitting this phase once", flush=True)
                return await self.run_task(prompt, files, model, conversation_id,
                                           pending_path=pending_path, wait_seconds=wait_seconds,
                                           upload_mode=upload_mode,
                                           _attempt=_attempt, _rl_attempt=_rl_attempt)
            journal["response"] = data = polled
            write_json(pending_path, journal)
            self._record_and_check_blocked(data)
            if data.get("status") in ACTIVE and self.workers > 1:
                await asyncio.sleep(CONCURRENT_POLL_SLEEP)

        if upload_rate_limited(data):
            if _rl_attempt < len(RATE_LIMIT_BACKOFF):
                delay = RATE_LIMIT_BACKOFF[_rl_attempt]
                archive = pending_path.with_suffix(f".ratelimit{_rl_attempt + 1}.{time.time_ns()}.json")
                pending_path.replace(archive)
                async with self._rl_lock:
                    now = time.monotonic()
                    self._rate_limit_until = max(self._rate_limit_until, now + delay)
                    if local_upload and self.workers > 1 and delay > 0:
                        self._upload_spacing = max(self._upload_spacing, 45.0)
                        self._next_upload_at = max(self._next_upload_at, self._rate_limit_until)
                print(f"  Gemini upload rate limit ({error_message(data)}); cooling down {delay}s ({_rl_attempt + 1}/{len(RATE_LIMIT_BACKOFF)})", flush=True)
                await self._wait_rate_limit_window(has_files=False, local_upload=False, respect_cooldown=True)
                return await self.run_task(prompt, files, model, conversation_id,
                                           pending_path=pending_path, wait_seconds=wait_seconds,
                                           upload_mode=upload_mode,
                                           _attempt=_attempt, _rl_attempt=_rl_attempt + 1)
            exc = GeminiBlockedError(
                f"Persistent Gemini ProcessFile rate limit after cooldown: {error_message(data)}"
            )
            self._blocked_error = exc
            raise exc

        if transient_transport_error(data) and _attempt < len(TRANSIENT_BACKOFF):
            delay = TRANSIENT_BACKOFF[_attempt]
            archive = pending_path.with_suffix(f".transient{_attempt + 1}.{time.time_ns()}.json")
            pending_path.replace(archive)
            print(f"  Transient MCP UI error ({error_message(data)}); retrying in {delay}s ({_attempt + 1}/{len(TRANSIENT_BACKOFF)})", flush=True)
            await asyncio.sleep(delay)
            return await self.run_task(prompt, files, model, conversation_id,
                                       pending_path=pending_path, wait_seconds=wait_seconds,
                                       upload_mode=upload_mode,
                                       _attempt=_attempt + 1, _rl_attempt=_rl_attempt)

        if "elapsed_seconds" not in journal:
            journal["elapsed_seconds"] = round(time.time() - journal["started"], 2)
            journal["credit_after"] = credit_snapshot(data)
            journal["credit_delta"] = credit_delta(journal["credit_before"], journal["credit_after"])
            for meta_key in ("linked_drive_files", "upload_routing"):
                if meta_key in data:
                    journal[meta_key] = data[meta_key]
            if journal["credit_after"] and self.workers == 1:
                self.credits = journal["credit_after"]
            write_json(pending_path, journal)
        return data


GeminiWebClient = GeminiClient


@asynccontextmanager
async def connect(runtime, input_roots, *, workers=1):
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client

    workers = max(1, int(workers))
    output_dir = runtime / "gemini-outputs"
    output_dir.mkdir(exist_ok=True)
    env, drive_mode = resolve_mcp_env(
        os.environ,
        workers=workers,
        output_dir=output_dir,
        input_roots=input_roots,
    )
    params = StdioServerParameters(
        command=str(MCP_PYTHON), args=["-m", "gemini_web_mcp", "serve"],
        cwd=str(MCP_ROOT), env=env,
    )
    with (runtime / "mcp.stderr.log").open("a", encoding="utf-8") as log:
        async with stdio_client(params, errlog=log) as (reader, writer):
            async with ClientSession(reader, writer) as session:
                await session.initialize()
                yield GeminiClient(session, output_dir, workers=workers, drive_mode=drive_mode)

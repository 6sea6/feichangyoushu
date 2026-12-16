"""Lazy-loaded Web Gemini transport adapter with single-channel lock and blocked=true hard stop.

Strictly transport-only: never reads answer databases, never builds math prompts, never parses
business verdicts. Pure sync tools can run without `mcp` or `asyncio` installed.
"""
from __future__ import annotations

from dataclasses import dataclass, field
import hashlib
import json
import os
from pathlib import Path
import re
import time
from typing import Any, Callable

from common import GEMINI_LOCK, digest, lock, read, write

MCP_SERVER_DIR = Path(r"D:\agent\mcp\gemini-web-mcp")
MCP_PYTHON = MCP_SERVER_DIR / ".venv/Scripts/python.exe"
MAX_ATTACHMENTS = 10
DEFAULT_MIN_PACE_SECONDS = 9.0
DEFAULT_WAIT_SECONDS = 90
DEFAULT_MODEL = "gemini-neon-task"
DEFAULT_PROXY = os.environ.get("GEMINI_MCP_PROXY", "http://127.0.0.1:7890")


class TransportBlockedError(RuntimeError):
    """Hard circuit-breaker (exit code 10). Never retry, never rotate account/model."""

    exit_code = 10

    def __init__(self, message: str, *, event: dict[str, Any]):
        super().__init__(message)
        self.event = event


class TransportUnavailableError(RuntimeError):
    """Account/model/MCP unavailable (exit code 3)."""

    exit_code = 3


class TransportSubmissionUncertainError(RuntimeError):
    """Submission failed or timed out with unknown remote receipt; requires reconciliation (exit code 2)."""

    exit_code = 2


@dataclass(frozen=True)
class TransportJob:
    """Minimal transport-only job contract."""

    job_id: str
    stage: str
    input_sha256: str
    model: str
    prompt: str
    files: list[dict[str, str]]  # [{"path": str, "sha256": str}]
    output_contract_version: str = "v2"
    fresh_conversation: bool = True
    metadata: dict[str, Any] = field(default_factory=dict)


def is_blocked_payload(data: Any) -> bool:
    """Detect blocked=true across top-level, nested error object, stringified error, or status."""
    if not isinstance(data, dict):
        return False
    if data.get("blocked") is True:
        return True
    if str(data.get("status") or "").strip().lower() == "blocked":
        return True
    err = data.get("error")
    if isinstance(err, dict):
        if err.get("blocked") is True:
            return True
        if str(err.get("code") or "").strip().lower() == "blocked":
            return True
    elif isinstance(err, str) and '"blocked": true' in err.lower():
        return True
    return False


def sanitize_blocked_event(
    *,
    stage: str,
    job_id: str,
    tool_name: str,
    raw_payload: Any,
) -> dict[str, Any]:
    """Build a desensitized blocked circuit-breaker event (strips cookies/session URLs/prompts)."""
    err = raw_payload.get("error") if isinstance(raw_payload, dict) else None
    err_summary = (
        {
            "code": err.get("code"),
            "blocked": err.get("blocked"),
            "message": str(err.get("message") or "")[:300],
        }
        if isinstance(err, dict)
        else (str(err)[:300] if err else "")
    )
    ts = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    event_seed = f"{ts}|{stage}|{job_id}|{tool_name}"
    event_id = "blk_" + hashlib.sha256(event_seed.encode("utf-8")).hexdigest()[:12]
    return {
        "event_id": event_id,
        "at": ts,
        "stage": stage,
        "job_id": job_id,
        "tool_name": tool_name,
        "status": raw_payload.get("status") if isinstance(raw_payload, dict) else "exception",
        "task_id": raw_payload.get("task_id") if isinstance(raw_payload, dict) else None,
        "error": err_summary,
    }


def extract_json_payload(text: str) -> dict[str, Any]:
    """Extract a single JSON object from a model text reply (strict fenced or bare JSON)."""
    s = (text or "").strip()
    if not s:
        raise ValueError("Empty text response from model")
    fenced = re.findall(r"```(?:json)?\s*\r?\n(.*?)```", s, flags=re.I | re.S)
    if len(fenced) == 1:
        return json.loads(fenced[0].strip())
    if len(fenced) > 1:
        # Try to find the unique valid JSON object block among fences.
        objs = []
        for blk in fenced:
            try:
                val = json.loads(blk.strip())
                if isinstance(val, dict):
                    objs.append(val)
            except ValueError:
                pass
        if len(objs) == 1:
            return objs[0]
        raise ValueError(f"Expected 1 JSON fenced block, found {len(fenced)}")
    if s.startswith("{"):
        return json.loads(s)
    start = s.find("{")
    end = s.rfind("}")
    if start != -1 and end > start:
        return json.loads(s[start : end + 1])
    raise ValueError("Could not locate JSON object in model reply")


def validate_job_attachments(
    job: TransportJob,
    *,
    allowed_roots: list[Path] | None = None,
    forbidden_substrings: list[str] | None = None,
) -> list[str]:
    """Enforce attachment count <= 10, exact SHA-256 verification, whitelist roots, and no forbidden paths."""
    if len(job.files) > MAX_ATTACHMENTS:
        raise ValueError(f"Job {job.job_id} has {len(job.files)} attachments (max {MAX_ATTACHMENTS})")
    resolved_roots = [Path(r).resolve() for r in (allowed_roots or [])]
    forbidden = [f.lower() for f in (forbidden_substrings or [])]
    out_paths: list[str] = []
    seen: set[str] = set()
    for item in job.files:
        p = Path(item["path"]).resolve()
        if not p.is_file():
            raise FileNotFoundError(f"Job {job.job_id} attachment missing: {p}")
        p_norm = os.path.normcase(str(p))
        if p_norm in seen:
            raise ValueError(f"Job {job.job_id} duplicate attachment: {p}")
        seen.add(p_norm)
        for bad in forbidden:
            if bad and bad in p_norm:
                raise ValueError(f"Job {job.job_id} attachment matches forbidden path fragment {bad!r}: {p}")
        if resolved_roots:
            if not any(
                p_norm == os.path.normcase(str(r)) or p_norm.startswith(os.path.normcase(str(r)) + os.sep)
                for r in resolved_roots
            ):
                raise ValueError(f"Job {job.job_id} attachment outside allowed whitelist roots: {p}")
        actual_sha = digest(p)
        expected_sha = str(item.get("sha256") or "")
        if not expected_sha or actual_sha != expected_sha:
            raise ValueError(f"Job {job.job_id} attachment hash mismatch for {p.name}")
        out_paths.append(str(p))
    return out_paths


class ReplayTransport:
    """Offline deterministic transport reading pre-recorded responses from <replay_dir>/<stage>/<job_id>.json."""

    def __init__(self, replay_dir: Path) -> None:
        self.replay_dir = Path(replay_dir).resolve()

    def preflight(self, model: str) -> dict[str, Any]:
        return {"provider": "replay", "model": model, "ok": True}

    def execute_job(
        self,
        job: TransportJob,
        *,
        job_dir: Path,
        allowed_roots: list[Path] | None = None,
        forbidden_substrings: list[str] | None = None,
    ) -> dict[str, Any]:
        validate_job_attachments(job, allowed_roots=allowed_roots, forbidden_substrings=forbidden_substrings)
        candidates = [
            self.replay_dir / job.stage / f"{job.job_id}.json",
            self.replay_dir / f"{job.job_id}.json",
        ]
        found = next((p for p in candidates if p.is_file()), None)
        if found is None:
            raise FileNotFoundError(
                f"Replay output missing for {job.stage}/{job.job_id} under {self.replay_dir}"
            )
        raw = read(found)
        if is_blocked_payload(raw):
            ev = sanitize_blocked_event(stage=job.stage, job_id=job.job_id, tool_name="replay", raw_payload=raw)
            write(job_dir / "blocked_event.json", ev)
            raise TransportBlockedError(f"Blocked payload in replay {job.job_id}", event=ev)
        if isinstance(raw, dict) and "parsed" in raw:
            parsed = raw["parsed"]
        elif isinstance(raw, dict) and "text" in raw and isinstance(raw["text"], str):
            parsed = extract_json_payload(raw["text"])
        else:
            parsed = raw
        record = {
            "provider": "replay",
            "job_id": job.job_id,
            "stage": job.stage,
            "input_sha256": job.input_sha256,
            "model": job.model,
            "replay_source": str(found),
            "parsed": parsed,
        }
        write(job_dir / "raw_response.json", record)
        return parsed


class WebGeminiTransport:
    """Real or injected-tool-client Web Gemini transport implementing full blocked=true & pending-task contract."""

    def __init__(
        self,
        *,
        lock_path: Path = GEMINI_LOCK,
        min_pace_seconds: float = DEFAULT_MIN_PACE_SECONDS,
        wait_seconds: int = DEFAULT_WAIT_SECONDS,
        tool_caller: Callable[[str, dict[str, Any]], dict[str, Any]] | None = None,
    ) -> None:
        self.lock_path = Path(lock_path)
        self.min_pace_seconds = min_pace_seconds
        self.wait_seconds = wait_seconds
        self._tool_caller = tool_caller
        self._last_submit_ts = 0.0

    def _call_tool_sync(self, tool_name: str, arguments: dict[str, Any]) -> dict[str, Any]:
        if self._tool_caller is not None:
            return self._tool_caller(tool_name, arguments)
        if getattr(self, "_session_rpc", None) is not None:
            return self._session_rpc.call(tool_name, arguments)
        return _call_real_mcp_sync(tool_name, arguments)

    def _check_blocked(self, data: Any, *, stage: str, job_id: str, tool_name: str, event_dir: Path) -> None:
        if is_blocked_payload(data):
            ev = sanitize_blocked_event(stage=stage, job_id=job_id, tool_name=tool_name, raw_payload=data)
            write(event_dir / "blocked_event.json", ev)
            raise TransportBlockedError(
                f"HARD STOP: Gemini returned blocked=true in {tool_name} ({stage}/{job_id})",
                event=ev,
            )

    def preflight(self, model: str, *, event_dir: Path) -> dict[str, Any]:
        """Verify account & target model availability via gemini_list_task_models(refresh=false)."""
        try:
            data = self._call_tool_sync("gemini_list_task_models", {"refresh": False})
        except Exception as exc:
            if "blocked" in str(exc).lower():
                ev = sanitize_blocked_event(
                    stage="preflight",
                    job_id="preflight",
                    tool_name="gemini_list_task_models",
                    raw_payload={"error": str(exc)},
                )
                write(event_dir / "blocked_event.json", ev)
                raise TransportBlockedError(f"HARD STOP: preflight blocked exception: {exc}", event=ev) from exc
            raise TransportUnavailableError(f"gemini_list_task_models failed: {exc}") from exc

        self._check_blocked(data, stage="preflight", job_id="preflight", tool_name="gemini_list_task_models", event_dir=event_dir)
        if data.get("usable") is False:
            raise TransportUnavailableError(f"Gemini account reported usable=false: {data}")
        models = data.get("models") or []
        names: set[str] = set()
        available_names: set[str] = set()
        for m in models:
            if isinstance(m, str):
                names.add(m)
                available_names.add(m)
            elif isinstance(m, dict):
                is_avail = m.get("available", True) is True
                for k in ("id", "name", "model", "slug"):
                    if m.get(k):
                        names.add(str(m[k]))
                        if is_avail:
                            available_names.add(str(m[k]))
        if names and model not in available_names:
            raise TransportUnavailableError(
                f"Requested model {model!r} not available in gemini_list_task_models: {sorted(available_names)}"
            )
        return {"provider": "web", "model": model, "available_models": sorted(available_names), "ok": True}

    def run_jobs(
        self,
        jobs: list[TransportJob],
        *,
        jobs_root: Path,
        allowed_roots: list[Path] | None = None,
        forbidden_substrings: list[str] | None = None,
        validate_parsed: Callable[[TransportJob, dict[str, Any]], None] | None = None,
        max_attempts: int = 2,
    ) -> dict[str, dict[str, Any]]:
        """Execute a sequence of transport jobs serially under the single global Gemini lock."""
        if not jobs:
            return {}
        results: dict[str, dict[str, Any]] = {}
        jobs_root = Path(jobs_root).resolve()
        jobs_root.mkdir(parents=True, exist_ok=True)

        # Skip launching MCP altogether if every job is already cached & input_sha256-matched.
        pending_jobs: list[TransportJob] = []
        for job in jobs:
            done_path = jobs_root / job.stage / job.job_id / "completed.json"
            if done_path.is_file():
                saved = read(done_path)
                if saved.get("input_sha256") == job.input_sha256 and isinstance(saved.get("parsed"), dict):
                    if validate_parsed is None:
                        results[job.job_id] = saved["parsed"]
                        continue
                    try:
                        validate_parsed(job, saved["parsed"])
                        results[job.job_id] = saved["parsed"]
                        continue
                    except Exception:
                        pass
            pending_jobs.append(job)

        if not pending_jobs:
            return results

        # Acquire shared lock WITHOUT triggering legacy qa/v2_full_2160 directory creation.
        with lock(self.lock_path, legacy_init=False, metadata={"consumer": "package_v2_web_runner"}):
            rpc_ctx = _PersistentMcpRpc() if self._tool_caller is None else None
            self._session_rpc = rpc_ctx
            try:
                if rpc_ctx is not None:
                    rpc_ctx.start()
                checked_models: set[str] = set()
                for job in pending_jobs:
                    if job.model not in checked_models:
                        self.preflight(job.model, event_dir=jobs_root)
                        checked_models.add(job.model)

                for idx, job in enumerate(pending_jobs, 1):
                    jdir = jobs_root / job.stage / job.job_id
                    jdir.mkdir(parents=True, exist_ok=True)
                    files_list = validate_job_attachments(
                        job,
                        allowed_roots=allowed_roots,
                        forbidden_substrings=forbidden_substrings,
                    )
                    print(
                        f"[{idx}/{len(pending_jobs)}] WEB {job.stage}/{job.job_id} | model={job.model} files={len(files_list)}",
                        flush=True,
                    )
                    results[job.job_id] = self._run_single_job_locked(
                        job,
                        jdir=jdir,
                        files_list=files_list,
                        validate_parsed=validate_parsed,
                        max_attempts=max_attempts,
                    )
            finally:
                self._session_rpc = None
                if rpc_ctx is not None:
                    rpc_ctx.close()
        return results

    def _run_single_job_locked(
        self,
        job: TransportJob,
        *,
        jdir: Path,
        files_list: list[str],
        validate_parsed: Callable[[TransportJob, dict[str, Any]], None] | None,
        max_attempts: int,
    ) -> dict[str, Any]:
        done_path = jdir / "completed.json"
        if done_path.is_file():
            saved = read(done_path)
            if saved.get("input_sha256") == job.input_sha256 and isinstance(saved.get("parsed"), dict):
                return saved["parsed"]

        pending_path = jdir / "pending_task.json"
        submitting_path = jdir / "submitting.json"

        # If a previous submission crashed before recording task_id, refuse blind double-submit.
        if submitting_path.is_file() and not pending_path.is_file():
            raise TransportSubmissionUncertainError(
                f"Job {job.stage}/{job.job_id} left an unresolved submitting journal ({submitting_path}); "
                f"verify remote task status before clearing"
            )

        last_err = ""
        for attempt in range(1, max_attempts + 1):
            data: dict[str, Any]
            if pending_path.is_file():
                pend = read(pending_path)
                if pend.get("input_sha256") != job.input_sha256:
                    raise TransportSubmissionUncertainError(
                        f"Pending task {pend.get('task_id')} input_sha256 does not match current job {job.job_id}"
                    )
                tid = pend["task_id"]
                data = {"status": "running", "task_id": tid}
            else:
                # Enforce minimum spacing between submissions.
                now = time.monotonic()
                wait = self.min_pace_seconds - (now - self._last_submit_ts)
                if self._last_submit_ts > 0 and wait > 0:
                    time.sleep(wait)
                write(
                    submitting_path,
                    {
                        "job_id": job.job_id,
                        "stage": job.stage,
                        "attempt": attempt,
                        "input_sha256": job.input_sha256,
                        "model": job.model,
                        "files_count": len(files_list),
                        "at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                    },
                )
                self._last_submit_ts = time.monotonic()
                submit_prompt = job.prompt
                if attempt > 1 and last_err:
                    submit_prompt = (
                        f"{job.prompt}\n\n"
                        f"【上次输出校验失败，请修正以下具体问题后重新输出完整严格 JSON】\n"
                        f"{last_err[:800]}"
                    )
                args: dict[str, Any] = {
                    "prompt": submit_prompt,
                    "model": job.model,
                    "wait_seconds": self.wait_seconds,
                }
                if files_list:
                    args["files"] = files_list
                try:
                    data = self._call_tool_sync("gemini_run_task", args)
                except Exception as exc:
                    if "blocked" in str(exc).lower():
                        ev = sanitize_blocked_event(
                            stage=job.stage,
                            job_id=job.job_id,
                            tool_name="gemini_run_task",
                            raw_payload={"error": str(exc)},
                        )
                        write(jdir / "blocked_event.json", ev)
                        submitting_path.unlink(missing_ok=True)
                        raise TransportBlockedError(f"HARD STOP: blocked during submit: {exc}", event=ev) from exc
                    raise TransportSubmissionUncertainError(
                        f"gemini_run_task raised exception with unknown remote state on {job.job_id}: {exc}"
                    ) from exc

                tid = data.get("task_id")
                if tid and data.get("status") in ("queued", "running"):
                    write(
                        pending_path,
                        {
                            "job_id": job.job_id,
                            "stage": job.stage,
                            "attempt": attempt,
                            "input_sha256": job.input_sha256,
                            "task_id": tid,
                            "model": job.model,
                        },
                    )
                # Server explicitly replied (whether succeeded, queued, failed, or blocked), so submission state is known.
                submitting_path.unlink(missing_ok=True)
                self._check_blocked(data, stage=job.stage, job_id=job.job_id, tool_name="gemini_run_task", event_dir=jdir)

            # Poll existing task_id until terminal state or blocked=true.
            tid = data.get("task_id")
            while data.get("status") in ("queued", "running"):
                if not tid:
                    raise TransportSubmissionUncertainError(f"Missing task_id for running job {job.job_id}")
                try:
                    data = self._call_tool_sync(
                        "gemini_task_result",
                        {"task_id": tid, "wait_seconds": self.wait_seconds},
                    )
                except Exception as exc:
                    if "blocked" in str(exc).lower():
                        ev = sanitize_blocked_event(
                            stage=job.stage,
                            job_id=job.job_id,
                            tool_name="gemini_task_result",
                            raw_payload={"error": str(exc), "task_id": tid},
                        )
                        write(jdir / "blocked_event.json", ev)
                        raise TransportBlockedError(f"HARD STOP: blocked during poll: {exc}", event=ev) from exc
                    raise TransportSubmissionUncertainError(
                        f"gemini_task_result failed while polling {tid}: {exc}"
                    ) from exc
                self._check_blocked(data, stage=job.stage, job_id=job.job_id, tool_name="gemini_task_result", event_dir=jdir)

            # Persist desensitized raw completion artifact before validation.
            pending_path.unlink(missing_ok=True)
            safe_raw = {
                "job_id": job.job_id,
                "stage": job.stage,
                "attempt": attempt,
                "task_id": tid,
                "status": data.get("status"),
                "model": data.get("model") or job.model,
                "ui_model_label": data.get("ui_model_label"),
                "uploaded_files_count": len(data.get("uploaded_files") or []),
                "run_seconds": data.get("run_seconds"),
                "text": data.get("text") or "",
                "error": data.get("error"),
            }
            write(jdir / f"raw_attempt_{attempt}.json", safe_raw)

            if data.get("status") != "succeeded":
                last_err = f"status={data.get('status')} error={data.get('error')}"
                continue

            try:
                parsed = extract_json_payload(data.get("text") or "")
                if validate_parsed is not None:
                    validate_parsed(job, parsed)
            except Exception as exc:
                last_err = f"validation_error: {exc}"
                print(f"  [{job.job_id} a{attempt}] VALIDATION_FAIL: {str(exc)[:220]}", flush=True)
                write(jdir / f"invalid_attempt_{attempt}.json", {"attempt": attempt, "error": str(exc)})
                continue

            print(f"  [{job.job_id} a{attempt}] DONE task_id={tid}", flush=True)
            write(
                done_path,
                {
                    "job_id": job.job_id,
                    "stage": job.stage,
                    "attempt": attempt,
                    "input_sha256": job.input_sha256,
                    "task_id": tid,
                    "model": safe_raw["model"],
                    "parsed": parsed,
                },
            )
            return parsed

        raise ValueError(f"Job {job.stage}/{job.job_id} failed after {max_attempts} attempt(s): {last_err}")


class _PersistentMcpRpc:
    """Keep a single MCP stdio server subprocess alive across all jobs/polls in one run_jobs() call."""

    def __init__(self) -> None:
        self._proc = None

    def start(self) -> None:
        import subprocess

        if not MCP_PYTHON.is_file():
            raise TransportUnavailableError(f"MCP venv python missing: {MCP_PYTHON}")
        self._proc = subprocess.Popen(
            [str(MCP_PYTHON), "-B", "-X", "utf8", str(Path(__file__).resolve()), "--mcp-session-stdio"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            bufsize=1,
        )
        ready = self._proc.stdout.readline().strip() if self._proc.stdout else ""
        if ready != "MCP_SESSION_READY":
            err = self._proc.stderr.read() if self._proc.stderr else ""
            self.close()
            raise TransportUnavailableError(f"Persistent MCP session failed to start (got={ready!r}): {err[:400]}")

    def call(self, tool_name: str, arguments: dict[str, Any]) -> dict[str, Any]:
        if self._proc is None or self._proc.stdin is None or self._proc.stdout is None:
            raise TransportUnavailableError("MCP session not started")
        req = json.dumps({"tool": tool_name, "arguments": arguments}, ensure_ascii=False)
        self._proc.stdin.write(req + "\n")
        self._proc.stdin.flush()
        line = self._proc.stdout.readline()
        if not line:
            err = self._proc.stderr.read() if self._proc.stderr else ""
            raise TransportUnavailableError(f"Persistent MCP session closed unexpectedly: {err[:400]}")
        resp = json.loads(line)
        if resp.get("_rpc_error"):
            raise RuntimeError(resp["_rpc_error"])
        return resp["result"]

    def close(self) -> None:
        if self._proc is not None:
            try:
                if self._proc.stdin:
                    self._proc.stdin.write('{"_close":true}\n')
                    self._proc.stdin.flush()
                    self._proc.stdin.close()
            except Exception:
                pass
            try:
                self._proc.wait(timeout=10)
            except Exception:
                self._proc.kill()
            self._proc = None


def _mcp_server_params():
    from mcp import StdioServerParameters

    env = dict(os.environ)
    env["GEMINI_MCP_PROXY"] = DEFAULT_PROXY
    env["GEMINI_MCP_WORKERS"] = "1"
    env["GEMINI_MCP_MIN_INTERVAL"] = str(DEFAULT_MIN_PACE_SECONDS)
    env["PYTHONUTF8"] = "1"
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    return StdioServerParameters(
        command=str(MCP_PYTHON),
        args=["-m", "gemini_web_mcp", "serve"],
        cwd=str(MCP_SERVER_DIR),
        env=env,
    )


def _extract_mcp_result(res: Any) -> dict[str, Any]:
    parts = []
    for item in getattr(res, "content", []) or []:
        t = getattr(item, "text", None)
        if t:
            parts.append(t)
    txt = "\n".join(parts).strip()
    if not txt:
        return {"status": "failed", "error": {"message": "Empty MCP response"}}
    try:
        return json.loads(txt)
    except ValueError:
        return {"status": "failed", "error": {"message": txt[:500]}}


def _call_real_mcp_sync(tool_name: str, arguments: dict[str, Any]) -> dict[str, Any]:
    """Single-call fallback using a temporary persistent RPC worker."""
    rpc = _PersistentMcpRpc()
    rpc.start()
    try:
        return rpc.call(tool_name, arguments)
    finally:
        rpc.close()


def _serve_persistent_mcp_stdio() -> None:
    """Worker entrypoint executed under MCP_PYTHON to hold one ClientSession for all parent RPC calls."""
    import asyncio
    import sys
    from mcp import ClientSession
    from mcp.client.stdio import stdio_client

    async def _loop() -> None:
        params = _mcp_server_params()
        async with stdio_client(params) as (read_stream, write_stream):
            async with ClientSession(read_stream, write_stream) as session:
                await session.initialize()
                sys.stdout.write("MCP_SESSION_READY\n")
                sys.stdout.flush()
                for raw_line in sys.stdin:
                    line = raw_line.strip()
                    if not line:
                        continue
                    req = json.loads(line)
                    if req.get("_close"):
                        break
                    try:
                        res = await session.call_tool(req["tool"], req["arguments"])
                        out = {"result": _extract_mcp_result(res)}
                    except Exception as exc:
                        out = {"_rpc_error": str(exc)}
                    sys.stdout.write(json.dumps(out, ensure_ascii=False) + "\n")
                    sys.stdout.flush()

    asyncio.run(_loop())


if __name__ == "__main__":
    import sys

    if "--mcp-session-stdio" in sys.argv:
        _serve_persistent_mcp_stdio()

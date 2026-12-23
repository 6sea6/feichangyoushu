"""Lazy-loaded Web Gemini transport adapter with single-channel lock and blocked=true hard stop.

Strictly transport-only: never reads answer databases, never builds math prompts, never parses
business verdicts. Pure sync tools can run without `mcp` or `asyncio` installed.
"""
from __future__ import annotations

from collections import deque
from collections.abc import Mapping
from contextlib import contextmanager
from concurrent.futures import ThreadPoolExecutor, as_completed
from dataclasses import dataclass, field
import hashlib
import json
import os
from pathlib import Path
import random
import re
import threading
import time
from typing import Any, Callable

from common import GEMINI_LOCK, digest, lock, read, write

MCP_SERVER_DIR = Path(r"D:\agent\mcp\gemini-web-mcp")
MCP_PYTHON = MCP_SERVER_DIR / ".venv/Scripts/python.exe"
MCP_CONFIG_PATH = Path.home() / ".gemini/config/mcp_config.json"
DRIVE_ENV_KEYS = (
    "GEMINI_MCP_DRIVE_REMOTE",
    "GEMINI_MCP_DRIVE_MODE",
    "GEMINI_MCP_DRIVE_PUBLIC_LINKS",
)
MAX_ATTACHMENTS = 10
MAX_DRIVE_URL_ATTACHMENTS = 26  # 2 text docs + up to 24 individual canonical Drive URL PNGs
DEFAULT_MIN_PACE_SECONDS = 9.0
CONCURRENT_MIN_INTERVAL = 20.0
DRIVE_CONCURRENT_MIN_INTERVAL = 7.0
CONCURRENT_UPLOAD_SPACING = 20.0
CONCURRENT_POLL_SLEEP = 1.0
DEFAULT_SUBMIT_JITTER_RANGE = (0.5, 2.5)
DEFAULT_COOLDOWN_EVERY_N_CALLS = 40
DEFAULT_COOLDOWN_SECONDS = 45.0
DEFAULT_WAIT_SECONDS = 90
DEFAULT_FORMAT_FIX_TIMEOUT_SECONDS = 300.0
DEFAULT_MODEL = "gemini-neon-task"
DEFAULT_PROXY = os.environ.get("GEMINI_MCP_PROXY", "http://127.0.0.1:7890")
TRANSIENT_BACKOFF = (10.0, 20.0, 35.0)
RATE_LIMIT_BACKOFF = (120.0, 240.0)
UPLOAD_RATE_LIMIT_RE = re.compile(
    r"UPLOAD_RATE_LIMITED|BardErrorInfo\s*1095|ProcessFile\s+RESOURCE_EXHAUSTED",
    re.I,
)
TRANSIENT_UI_RE = re.compile(
    r"Could not find the ['\"].*mode toggle|Could not locate file upload input|"
    r"MODEL_PICKER_UNAVAILABLE:|INCOMPLETE_JSON_RESPONSE:|TASK_NO_NEW_RESPONSE:|"
    r"UPLOAD_FAILED:|TASK_NOT_STARTED:|Timeout \d+ms exceeded|Target .* closed|Execution context was destroyed|"
    r"net::ERR_|Page\.goto|Navigation failed|Connection reset|temporarily unavailable",
    re.I,
)
UNKNOWN_TASK_ID_RE = re.compile(r"unknown task_id", re.I)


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


def _load_mcp_config_gemini_env(mcp_config_path: Path | None = None) -> dict[str, str]:
    """Read optional mcpServers['gemini-web']['env'] from mcp_config.json without failing if absent."""
    cfg_path = mcp_config_path
    if cfg_path is None:
        override = os.environ.get("GEMINI_MCP_CONFIG_PATH", "").strip()
        cfg_path = Path(override).expanduser() if override else MCP_CONFIG_PATH
    try:
        if not cfg_path.is_file():
            return {}
        raw = json.loads(cfg_path.read_text(encoding="utf-8-sig"))
        servers = raw.get("mcpServers") if isinstance(raw, dict) else None
        gw = servers.get("gemini-web") if isinstance(servers, dict) else None
        env_block = gw.get("env") if isinstance(gw, dict) else None
        if not isinstance(env_block, dict):
            return {}
        return {str(k): str(v) for k, v in env_block.items() if v is not None and str(v).strip() != ""}
    except Exception:
        return {}


def resolve_gemini_mcp_env(
    *,
    base_env: Mapping[str, str] | None = None,
    mcp_config_path: Path | None = None,
) -> dict[str, str]:
    """Build subprocess env inheriting os.environ first, falling back to mcp_config.json for Drive & proxy vars."""
    env = dict(os.environ if base_env is None else base_env)
    cfg_env = _load_mcp_config_gemini_env(mcp_config_path=mcp_config_path)
    for key in DRIVE_ENV_KEYS:
        if not str(env.get(key) or "").strip() and key in cfg_env:
            env[key] = cfg_env[key]
    if not str(env.get("GEMINI_MCP_PROXY") or "").strip():
        if "GEMINI_MCP_PROXY" in cfg_env:
            env["GEMINI_MCP_PROXY"] = cfg_env["GEMINI_MCP_PROXY"]
        elif DEFAULT_PROXY:
            env["GEMINI_MCP_PROXY"] = DEFAULT_PROXY
    if not str(env.get("GEMINI_MCP_MIN_INTERVAL") or "").strip() and "GEMINI_MCP_MIN_INTERVAL" in cfg_env:
        env["GEMINI_MCP_MIN_INTERVAL"] = cfg_env["GEMINI_MCP_MIN_INTERVAL"]
    return env


def is_drive_enabled(env: Mapping[str, str] | None = None) -> bool:
    """Return True when Google Drive staging is active (remote configured and mode != 'off')."""
    src = env if env is not None else resolve_gemini_mcp_env()
    remote = str(src.get("GEMINI_MCP_DRIVE_REMOTE") or "").strip()
    if not remote:
        return False
    mode = str(src.get("GEMINI_MCP_DRIVE_MODE") or "").strip().lower()
    if not mode:
        return True  # Matches gemini_web_mcp/config.py: default 'auto' when remote is set.
    return mode in ("auto", "always")


_TREE_HEADER_RE = re.compile(r"^(?:JSON|Tree|树|树视图|代码|Code)$", re.I)
_COPY_PATH_TOKENS = frozenset({"Copy path", "复制路径"})
_BARE_JSON_WIDGET_RE = re.compile(
    r"^\s*JSON(?:\s+(?:Tree|树|树视图))?(?:\s+(?:代码|Code))?\s*$",
    re.I,
)


def _parse_gemini_tree_json(text: str) -> dict[str, Any]:
    """Strictly parse Gemini web's unexpanded JSON Tree-view DOM dump if it slips past UI expansion.

    Only activates when the text carries an explicit Gemini JSON Tree header + Copy path markers;
    rejects bare 'JSON', corrupt/truncated tokens, or invalid scalar syntax.
    """
    lines = [ln.strip() for ln in (text or "").splitlines() if ln.strip()]
    if len(lines) < 5:
        raise ValueError("Not a Gemini Tree-view JSON payload")
    first_brace = next((idx for idx, ln in enumerate(lines[:8]) if ln == "{"), None)
    if first_brace is None or first_brace < 2:
        raise ValueError("Missing Gemini Tree-view header before root '{'")
    header = lines[:first_brace]
    has_json_hdr = any(h.upper() == "JSON" for h in header)
    has_tree_hdr = any(h.lower() in ("tree", "树", "树视图") for h in header)
    if not (has_json_hdr and has_tree_hdr) or not all(_TREE_HEADER_RE.match(h) for h in header):
        raise ValueError("Unrecognized Gemini Tree-view header")
    if not any(ln in _COPY_PATH_TOKENS for ln in lines[first_brace + 1 :]):
        raise ValueError("Missing Copy path markers in Tree-view payload")

    root: dict[str, Any] = {}
    stack: list[dict[str, Any] | list[Any]] = [root]
    i = first_brace + 1
    n = len(lines)
    parsed_fields = 0

    while i < n:
        tok = lines[i]
        if tok in _COPY_PATH_TOKENS:
            i += 1
            continue
        if tok == "}":
            if len(stack) <= 1 or not isinstance(stack[-1], dict):
                raise ValueError(f"Unexpected closing '}}' in Tree-view JSON at token {i}")
            stack.pop()
            i += 1
            continue
        if tok == "]":
            if len(stack) <= 1 or not isinstance(stack[-1], list):
                raise ValueError(f"Unexpected closing ']' in Tree-view JSON at token {i}")
            stack.pop()
            i += 1
            continue
        if i + 2 >= n or lines[i + 1] != ":":
            raise ValueError(f"Malformed Tree-view key/value triple near token {i}: {tok!r}")
        key_tok = tok
        val_tok = lines[i + 2]
        i += 3

        push_container = False
        if val_tok == "{":
            val: Any = {}
            push_container = True
        elif val_tok == "[":
            val = []
            push_container = True
        elif val_tok == "{}":
            val = {}
        elif val_tok == "[]":
            val = []
        else:
            val = json.loads(val_tok)

        if re.fullmatch(r"\d+", key_tok):
            idx_num = int(key_tok)
            target_pos = None
            for pos in range(len(stack) - 1, -1, -1):
                if isinstance(stack[pos], list) and len(stack[pos]) == idx_num:
                    target_pos = pos
                    break
            if target_pos is None:
                raise ValueError(f"Tree-view JSON array index {idx_num} does not match any open list")
            del stack[target_pos + 1 :]
            target_list = stack[-1]
            assert isinstance(target_list, list)
            target_list.append(val)
            if push_container:
                stack.append(val)
        else:
            if key_tok.startswith('"') and key_tok.endswith('"'):
                key_str = json.loads(key_tok)
                if not isinstance(key_str, str):
                    raise ValueError(f"Invalid Tree-view JSON key: {key_tok!r}")
            else:
                if any(ch.isspace() or ord(ch) < 32 for ch in key_tok):
                    raise ValueError(f"Invalid unquoted Tree-view key: {key_tok!r}")
                key_str = key_tok
            while len(stack) > 1 and isinstance(stack[-1], list):
                stack.pop()
            if not isinstance(stack[-1], dict):
                raise ValueError(f"Tree-view key {key_str!r} has no open object container")
            if key_str in stack[-1]:
                raise ValueError(f"Duplicate or ambiguous Tree-view key {key_str!r}")
            stack[-1][key_str] = val
            if push_container:
                stack.append(val)
        parsed_fields += 1

    if parsed_fields == 0 or not root:
        raise ValueError("Empty Gemini Tree-view JSON object")
    return root


def extract_json_payload(text: str) -> dict[str, Any]:
    """Extract a single JSON object from a model text reply (strict fenced, bare JSON, or strict Tree-view fallback)."""
    s = (text or "").strip()
    if not s:
        raise ValueError("Empty text response from model")
    if _BARE_JSON_WIDGET_RE.match(s):
        raise ValueError("Incomplete Gemini JSON widget placeholder without payload")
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
        try:
            return json.loads(s)
        except ValueError:
            pass
    start = s.find("{")
    end = s.rfind("}")
    if start != -1 and end > start:
        try:
            return json.loads(s[start : end + 1])
        except ValueError:
            pass
    # Strict fallback for Gemini's unexpanded JSON Tree-view widget.
    try:
        return _parse_gemini_tree_json(s)
    except ValueError as tree_exc:
        if start != -1 and end > start:
            # Re-raise standard JSON decode failure when text looked like broken JSON rather than Tree view.
            json.loads(s[start : end + 1])
        raise ValueError(f"Could not locate JSON object in model reply ({tree_exc})") from tree_exc


def validate_job_attachments(
    job: TransportJob,
    *,
    allowed_roots: list[Path] | None = None,
    forbidden_substrings: list[str] | None = None,
    max_attachments: int | None = None,
) -> list[str]:
    """Enforce attachment count <= limit (10 standard, up to 14 for opt-in Drive URL mode), SHA-256, and roots."""
    if max_attachments is None:
        limit = MAX_DRIVE_URL_ATTACHMENTS if job.metadata.get("individual_drive_urls") else MAX_ATTACHMENTS
    else:
        limit = int(max_attachments)
    if len(job.files) > limit:
        raise ValueError(f"Job {job.job_id} has {len(job.files)} attachments (max {limit})")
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


def _error_message(data: Any) -> str:
    if not isinstance(data, dict):
        return str(data)
    err = data.get("error")
    if isinstance(err, dict):
        return str(err.get("message") or data.get("message") or data.get("status") or "")
    if err:
        return str(err)
    return str(data.get("message") or data.get("status") or "")


def _is_upload_rate_limited(data: Any) -> bool:
    if not isinstance(data, dict) or data.get("status") != "failed":
        return False
    if is_blocked_payload(data):
        return False
    return bool(UPLOAD_RATE_LIMIT_RE.search(_error_message(data)))


def _is_transient_transport_error(data: Any) -> bool:
    if not isinstance(data, dict) or data.get("status") != "failed":
        return False
    if is_blocked_payload(data) or _is_upload_rate_limited(data):
        return False
    return bool(TRANSIENT_UI_RE.search(_error_message(data)))


def _is_unknown_task_id(data: Any) -> bool:
    if not isinstance(data, dict):
        return False
    return bool(UNKNOWN_TASK_ID_RE.search(_error_message(data)))


class WebGeminiTransport:
    """Real or injected-tool-client Web Gemini transport implementing full blocked=true, concurrency & pending-task contract."""

    def __init__(
        self,
        *,
        lock_path: Path = GEMINI_LOCK,
        workers: int = 1,
        min_pace_seconds: float | None = None,
        upload_spacing: float | None = None,
        poll_sleep: float = CONCURRENT_POLL_SLEEP,
        wait_seconds: int = DEFAULT_WAIT_SECONDS,
        format_fix_timeout_seconds: float = DEFAULT_FORMAT_FIX_TIMEOUT_SECONDS,
        rate_limit_backoff: tuple[float, ...] = RATE_LIMIT_BACKOFF,
        transient_backoff: tuple[float, ...] = TRANSIENT_BACKOFF,
        tool_caller: Callable[[str, dict[str, Any]], dict[str, Any]] | None = None,
        drive_enabled: bool | None = None,
        upload_mode: str | None = None,
        mcp_config_path: Path | None = None,
        max_files: int | None = None,
        submit_jitter_range: tuple[float, float] | None = None,
        cooldown_every_n_calls: int | None = None,
        cooldown_seconds: float | None = None,
    ) -> None:
        self.lock_path = Path(lock_path)
        self.workers = max(1, int(workers))
        self._mcp_config_path = mcp_config_path
        resolved_env = resolve_gemini_mcp_env(mcp_config_path=mcp_config_path)
        self.drive_enabled = is_drive_enabled(resolved_env) if drive_enabled is None else bool(drive_enabled)
        self.upload_mode = upload_mode if upload_mode is not None else ("drive" if self.drive_enabled else None)
        self.max_files = max(MAX_ATTACHMENTS, int(max_files)) if max_files is not None else MAX_ATTACHMENTS
        if min_pace_seconds is None:
            if self.workers == 1:
                self.min_pace_seconds = DRIVE_CONCURRENT_MIN_INTERVAL if self.drive_enabled else DEFAULT_MIN_PACE_SECONDS
            else:
                self.min_pace_seconds = 1.0
        else:
            self.min_pace_seconds = max(0.0, float(min_pace_seconds))
        if upload_spacing is None:
            self._upload_spacing = CONCURRENT_UPLOAD_SPACING if self.workers > 1 else 0.0
        else:
            self._upload_spacing = max(0.0, float(upload_spacing))
        if submit_jitter_range is None:
            self._submit_jitter_range = (
                (0.0, 0.0) if (tool_caller is not None or self.min_pace_seconds <= 0.0) else DEFAULT_SUBMIT_JITTER_RANGE
            )
        else:
            lo = max(0.0, float(submit_jitter_range[0]))
            hi = max(lo, float(submit_jitter_range[1]))
            self._submit_jitter_range = (lo, hi)
        if cooldown_every_n_calls is None:
            self._cooldown_every_n_calls = 0 if tool_caller is not None else DEFAULT_COOLDOWN_EVERY_N_CALLS
        else:
            self._cooldown_every_n_calls = max(0, int(cooldown_every_n_calls))
        if cooldown_seconds is None:
            self._cooldown_seconds = 0.0 if tool_caller is not None else DEFAULT_COOLDOWN_SECONDS
        else:
            self._cooldown_seconds = max(0.0, float(cooldown_seconds))
        self.poll_sleep = max(0.0, float(poll_sleep))
        self.wait_seconds = wait_seconds
        self.format_fix_timeout_seconds = max(0.01, float(format_fix_timeout_seconds))
        self.rate_limit_backoff = tuple(rate_limit_backoff)
        self.transient_backoff = tuple(transient_backoff)
        self._tool_caller = tool_caller
        self._format_fix_settle_seconds = 0.0 if tool_caller is not None else 2.5
        self._last_submit_ts = 0.0
        self._next_upload_at = 0.0
        self._rate_limit_until = 0.0
        self._completed_remote_calls = 0
        self._state_lock = threading.Lock()
        self._tool_lock = threading.Lock()
        self._session_rpc: _PersistentMcpRpc | None = None
        self._session_active = False
        self._checked_models: set[str] = set()
        self._blocked_error: TransportBlockedError | None = None

    def _effective_job_upload_mode(self, job: TransportJob) -> str | None:
        """Resolve wire-only upload_mode for a job (never part of job.input_sha256 or checkpoint equality)."""
        override = job.metadata.get("upload_mode") if isinstance(job.metadata, dict) else None
        if isinstance(override, str) and override.strip():
            return override.strip().lower()
        return self.upload_mode

    def _is_drive_linked_job(self, *, files_list: list[str], upload_mode: str | None) -> bool:
        if not files_list:
            return False
        if upload_mode == "drive":
            return True
        if upload_mode == "local":
            return False
        return self.drive_enabled

    def _check_shared_blocked(self) -> None:
        with self._state_lock:
            err = self._blocked_error
        if err is not None:
            raise err

    def _record_blocked(self, exc: TransportBlockedError) -> TransportBlockedError:
        with self._state_lock:
            if self._blocked_error is None:
                self._blocked_error = exc
            return self._blocked_error

    def _sleep_interruptible(self, seconds: float) -> None:
        deadline = time.monotonic() + max(0.0, seconds)
        while True:
            self._check_shared_blocked()
            rem = deadline - time.monotonic()
            if rem <= 0:
                return
            time.sleep(min(rem, 0.5))

    def _wait_submit_window(self, *, has_files: bool, is_drive_upload: bool = False) -> None:
        with self._state_lock:
            if self._blocked_error is not None:
                raise self._blocked_error
            now = time.monotonic()
            target = max(now, self._rate_limit_until)
            if self._last_submit_ts > 0 and self.min_pace_seconds > 0:
                j_lo, j_hi = self._submit_jitter_range
                jitter = random.uniform(j_lo, j_hi) if j_hi > 0 else 0.0
                target = max(target, self._last_submit_ts + self.min_pace_seconds + jitter)
            # Bypass 20s local upload stagger for 0-file jobs AND Drive-linked jobs.
            if has_files and (not is_drive_upload) and self.workers > 1 and self._upload_spacing > 0:
                target = max(target, self._next_upload_at)
                self._next_upload_at = target + self._upload_spacing
            self._last_submit_ts = max(self._last_submit_ts, target)

        while True:
            with self._state_lock:
                if self._blocked_error is not None:
                    raise self._blocked_error
                effective = max(target, self._rate_limit_until)
            rem = effective - time.monotonic()
            if rem <= 0:
                return
            time.sleep(min(rem, 0.5))

    def _record_remote_call_completed(self) -> None:
        """Optionally schedule a brief breather every N completed remote calls during bulk runs."""
        if self._cooldown_every_n_calls <= 0 or self._cooldown_seconds <= 0.0:
            return
        with self._state_lock:
            self._completed_remote_calls += 1
            count = self._completed_remote_calls
            if count % self._cooldown_every_n_calls == 0:
                self._rate_limit_until = max(self._rate_limit_until, time.monotonic() + self._cooldown_seconds)
                print(
                    f"  [web-runner] completed {count} remote calls; inserting {self._cooldown_seconds:.0f}s breather",
                    flush=True,
                )

    def _call_tool_sync(self, tool_name: str, arguments: dict[str, Any]) -> dict[str, Any]:
        self._check_shared_blocked()
        if self._tool_caller is not None:
            if self.workers > 1:
                with self._tool_lock:
                    self._check_shared_blocked()
                    return self._tool_caller(tool_name, arguments)
            return self._tool_caller(tool_name, arguments)
        rpc = self._session_rpc
        if rpc is not None:
            return rpc.call(tool_name, arguments)
        return _call_real_mcp_sync(tool_name, arguments)

    def _check_blocked(self, data: Any, *, stage: str, job_id: str, tool_name: str, event_dir: Path) -> None:
        if is_blocked_payload(data):
            ev = sanitize_blocked_event(stage=stage, job_id=job_id, tool_name=tool_name, raw_payload=data)
            write(event_dir / "blocked_event.json", ev)
            exc = TransportBlockedError(
                f"HARD STOP: Gemini returned blocked=true in {tool_name} ({stage}/{job_id})",
                event=ev,
            )
            raise self._record_blocked(exc)

    def preflight(self, model: str, *, event_dir: Path) -> dict[str, Any]:
        """Verify account & target model availability via gemini_list_task_models(refresh=false)."""
        try:
            data = self._call_tool_sync("gemini_list_task_models", {"refresh": False})
        except TransportBlockedError:
            raise
        except Exception as exc:
            if "blocked" in str(exc).lower():
                ev = sanitize_blocked_event(
                    stage="preflight",
                    job_id="preflight",
                    tool_name="gemini_list_task_models",
                    raw_payload={"error": str(exc)},
                )
                write(event_dir / "blocked_event.json", ev)
                raise self._record_blocked(
                    TransportBlockedError(f"HARD STOP: preflight blocked exception: {exc}", event=ev)
                ) from exc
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

    def _ensure_model_preflight(self, model: str, *, event_dir: Path) -> None:
        with self._state_lock:
            if model in self._checked_models:
                return
        self.preflight(model, event_dir=event_dir)
        with self._state_lock:
            self._checked_models.add(model)

    @contextmanager
    def session(
        self,
        *,
        jobs_root: Path,
        models: list[str] | None = None,
    ):
        """Hold one global Gemini lock and one persistent MCP server across many concurrent run_jobs calls."""
        jobs_root = Path(jobs_root).resolve()
        jobs_root.mkdir(parents=True, exist_ok=True)
        if self._session_active:
            for m in models or []:
                self._ensure_model_preflight(m, event_dir=jobs_root)
            yield self
            return

        if str(os.environ.get("GEMINI_MCP_MIN_INTERVAL") or "").strip():
            mcp_min_interval: float | None = None
        elif self.drive_enabled:
            mcp_min_interval = DRIVE_CONCURRENT_MIN_INTERVAL
        else:
            mcp_min_interval = CONCURRENT_MIN_INTERVAL if self.workers > 1 else self.min_pace_seconds
        with lock(
            self.lock_path,
            legacy_init=False,
            metadata={"consumer": "package_v2_web_runner", "workers": self.workers, "drive_enabled": self.drive_enabled},
        ):
            rpc_ctx = (
                _PersistentMcpRpc(
                    workers=self.workers,
                    min_interval=mcp_min_interval,
                    max_files=self.max_files,
                )
                if self._tool_caller is None
                else None
            )
            with self._state_lock:
                self._blocked_error = None
                self._checked_models = set()
                self._session_rpc = rpc_ctx
                self._session_active = True
            try:
                if rpc_ctx is not None:
                    rpc_ctx.start()
                for m in dict.fromkeys(models or []):
                    self._ensure_model_preflight(m, event_dir=jobs_root)
                yield self
            finally:
                with self._state_lock:
                    self._session_active = False
                    self._session_rpc = None
                    self._checked_models.clear()
                if rpc_ctx is not None:
                    rpc_ctx.close()

    def partition_cached_jobs(
        self,
        jobs: list[TransportJob],
        *,
        jobs_root: Path,
        validate_parsed: Callable[[TransportJob, dict[str, Any]], None] | None = None,
    ) -> tuple[dict[str, dict[str, Any]], list[TransportJob]]:
        """Split jobs into valid completed-cache hits and pending jobs needing remote execution."""
        cached: dict[str, dict[str, Any]] = {}
        pending: list[TransportJob] = []
        jobs_root = Path(jobs_root).resolve()
        for job in jobs:
            done_path = jobs_root / job.stage / job.job_id / "completed.json"
            if done_path.is_file():
                saved = read(done_path)
                if saved.get("input_sha256") == job.input_sha256 and isinstance(saved.get("parsed"), dict):
                    if validate_parsed is None:
                        cached[job.job_id] = saved["parsed"]
                        continue
                    try:
                        validate_parsed(job, saved["parsed"])
                        cached[job.job_id] = saved["parsed"]
                        continue
                    except Exception:
                        pass
            pending.append(job)
        return cached, pending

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
        """Execute transport jobs (serially when workers=1, concurrently when workers>1) under one Gemini lock."""
        if not jobs:
            return {}
        jobs_root = Path(jobs_root).resolve()
        jobs_root.mkdir(parents=True, exist_ok=True)

        # Skip launching MCP altogether if every job is already cached & input_sha256-matched.
        results, pending_jobs = self.partition_cached_jobs(
            jobs,
            jobs_root=jobs_root,
            validate_parsed=validate_parsed,
        )
        if not pending_jobs:
            return results

        unique_models = list(dict.fromkeys(j.model for j in pending_jobs))
        with self.session(jobs_root=jobs_root, models=unique_models):
            def _exec_one(idx: int, job: TransportJob) -> tuple[str, dict[str, Any]]:
                self._check_shared_blocked()
                jdir = jobs_root / job.stage / job.job_id
                jdir.mkdir(parents=True, exist_ok=True)
                files_list = validate_job_attachments(
                    job,
                    allowed_roots=allowed_roots,
                    forbidden_substrings=forbidden_substrings,
                )
                print(
                    f"[{idx}/{len(pending_jobs)}] WEB {job.stage}/{job.job_id} | model={job.model} files={len(files_list)} workers={self.workers}",
                    flush=True,
                )
                parsed = self._run_single_job_locked(
                    job,
                    jdir=jdir,
                    files_list=files_list,
                    validate_parsed=validate_parsed,
                    max_attempts=max_attempts,
                )
                return job.job_id, parsed

            if self.workers == 1 or len(pending_jobs) == 1:
                for idx, job in enumerate(pending_jobs, 1):
                    jid, parsed = _exec_one(idx, job)
                    results[jid] = parsed
            else:
                first_exc: Exception | None = None
                with ThreadPoolExecutor(max_workers=min(self.workers, len(pending_jobs))) as pool:
                    fut_map = {
                        pool.submit(_exec_one, idx, job): job
                        for idx, job in enumerate(pending_jobs, 1)
                    }
                    for fut in as_completed(fut_map):
                        try:
                            jid, parsed = fut.result()
                            results[jid] = parsed
                        except TransportBlockedError as exc:
                            self._record_blocked(exc)
                            for pending_fut in fut_map:
                                pending_fut.cancel()
                            if not isinstance(first_exc, TransportBlockedError):
                                first_exc = exc
                        except Exception as exc:
                            if first_exc is None:
                                first_exc = exc
                if self._blocked_error is not None:
                    raise self._blocked_error
                if first_exc is not None:
                    raise first_exc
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

        effective_upload_mode = self._effective_job_upload_mode(job)
        is_drive_upload = self._is_drive_linked_job(files_list=files_list, upload_mode=effective_upload_mode)
        last_err = ""
        attempt = 1
        rl_attempt = 0
        transient_attempt = 0
        orphan_resubmits = 0
        while attempt <= max_attempts:
            self._check_shared_blocked()
            data: dict[str, Any]
            resumed = pending_path.is_file()
            if resumed:
                pend = read(pending_path)
                if pend.get("input_sha256") != job.input_sha256:
                    raise TransportSubmissionUncertainError(
                        f"Pending task {pend.get('task_id')} input_sha256 does not match current job {job.job_id}"
                    )
                tid = pend["task_id"]
                data = {"status": "running", "task_id": tid}
            else:
                self._wait_submit_window(has_files=bool(files_list), is_drive_upload=is_drive_upload)
                self._check_shared_blocked()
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
                submit_prompt = job.prompt
                if attempt > 1 and last_err:
                    retry_target = "完整独立 .tex 代码块" if job.output_contract_version == "raw_text" else "完整严格 JSON"
                    submit_prompt = (
                        f"{job.prompt}\n\n"
                        f"【上次输出校验失败，请修正以下全部问题后重新输出{retry_target}】\n"
                        f"{last_err[:2600]}"
                    )
                submit_wait = 0 if self.workers > 1 else self.wait_seconds
                args: dict[str, Any] = {
                    "prompt": submit_prompt,
                    "model": job.model,
                    "wait_seconds": submit_wait,
                }
                if files_list:
                    args["files"] = files_list
                    if effective_upload_mode is not None:
                        args["upload_mode"] = effective_upload_mode
                try:
                    data = self._call_tool_sync("gemini_run_task", args)
                except TransportBlockedError:
                    submitting_path.unlink(missing_ok=True)
                    raise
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
                        raise self._record_blocked(
                            TransportBlockedError(f"HARD STOP: blocked during submit: {exc}", event=ev)
                        ) from exc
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
            orphaned_resubmit = False
            while data.get("status") in ("queued", "running"):
                self._check_shared_blocked()
                if not tid:
                    raise TransportSubmissionUncertainError(f"Missing task_id for running job {job.job_id}")
                poll_wait = 0 if self.workers > 1 else self.wait_seconds
                try:
                    data = self._call_tool_sync(
                        "gemini_task_result",
                        {"task_id": tid, "wait_seconds": poll_wait},
                    )
                except TransportBlockedError:
                    raise
                except Exception as exc:
                    if "blocked" in str(exc).lower():
                        ev = sanitize_blocked_event(
                            stage=job.stage,
                            job_id=job.job_id,
                            tool_name="gemini_task_result",
                            raw_payload={"error": str(exc), "task_id": tid},
                        )
                        write(jdir / "blocked_event.json", ev)
                        raise self._record_blocked(
                            TransportBlockedError(f"HARD STOP: blocked during poll: {exc}", event=ev)
                        ) from exc
                    raise TransportSubmissionUncertainError(
                        f"gemini_task_result failed while polling {tid}: {exc}"
                    ) from exc
                self._check_blocked(data, stage=job.stage, job_id=job.job_id, tool_name="gemini_task_result", event_dir=jdir)
                if _is_unknown_task_id(data):
                    if resumed and orphan_resubmits < 1:
                        archive = pending_path.with_suffix(f".{time.time_ns()}.orphaned.json")
                        if pending_path.is_file():
                            pending_path.replace(archive)
                        orphan_resubmits += 1
                        orphaned_resubmit = True
                        print(
                            f"  [{job.job_id}] MCP restarted and lost {tid}; archived journal and resubmitting once",
                            flush=True,
                        )
                        break
                    raise TransportSubmissionUncertainError(
                        f"MCP lost task_id {tid} for {job.stage}/{job.job_id} ({_error_message(data)})"
                    )
                if data.get("status") in ("queued", "running") and self.workers > 1 and self.poll_sleep > 0:
                    self._sleep_interruptible(self.poll_sleep)

            if orphaned_resubmit:
                continue

            # Persist desensitized raw completion artifact before validation.
            pending_path.unlink(missing_ok=True)
            linked_drive_files = data.get("linked_drive_files") or []
            upload_routing = data.get("upload_routing")
            safe_raw = {
                "job_id": job.job_id,
                "stage": job.stage,
                "attempt": attempt,
                "task_id": tid,
                "conversation_id": data.get("conversation_id"),
                "status": data.get("status"),
                "model": data.get("model") or job.model,
                "ui_model_label": data.get("ui_model_label"),
                "uploaded_files_count": len(data.get("uploaded_files") or []),
                "linked_drive_files": linked_drive_files,
                "upload_routing": upload_routing,
                "run_seconds": data.get("run_seconds"),
                "text": data.get("text") or "",
                "error": data.get("error"),
            }
            write(jdir / f"raw_attempt_{attempt}.json", safe_raw)
            self._record_remote_call_completed()

            # Non-blocked upload rate limit: shared cooldown + adaptive upload stagger, do not burn validation attempts.
            if _is_upload_rate_limited(data):
                if rl_attempt < len(self.rate_limit_backoff):
                    delay = self.rate_limit_backoff[rl_attempt]
                    rl_attempt += 1
                    with self._state_lock:
                        now = time.monotonic()
                        self._rate_limit_until = max(self._rate_limit_until, now + delay)
                        if (not is_drive_upload) and self.workers > 1 and delay > 0:
                            self._upload_spacing = max(self._upload_spacing, 45.0)
                            self._next_upload_at = max(self._next_upload_at, self._rate_limit_until)
                    print(
                        f"  [{job.job_id}] UPLOAD_RATE_LIMITED ({_error_message(data)[:160]}); "
                        f"cooling down {delay:.0f}s ({rl_attempt}/{len(self.rate_limit_backoff)})",
                        flush=True,
                    )
                    self._sleep_interruptible(delay)
                    continue
                ev = sanitize_blocked_event(
                    stage=job.stage,
                    job_id=job.job_id,
                    tool_name="gemini_task_result",
                    raw_payload={"status": "blocked", "error": {"code": "UPLOAD_RATE_LIMITED", "blocked": True, "message": _error_message(data)}},
                )
                write(jdir / "blocked_event.json", ev)
                raise self._record_blocked(
                    TransportBlockedError(
                        f"HARD STOP: persistent upload rate limit on {job.stage}/{job.job_id}: {_error_message(data)}",
                        event=ev,
                    )
                )

            # Non-blocked transient UI/navigation error: backoff retry without burning validation attempts.
            if _is_transient_transport_error(data) and transient_attempt < len(self.transient_backoff):
                delay = self.transient_backoff[transient_attempt]
                transient_attempt += 1
                print(
                    f"  [{job.job_id}] TRANSIENT_UI ({_error_message(data)[:160]}); "
                    f"retrying in {delay:.0f}s ({transient_attempt}/{len(self.transient_backoff)})",
                    flush=True,
                )
                self._sleep_interruptible(delay)
                continue

            if data.get("status") != "succeeded":
                last_err = f"status={data.get('status')} error={data.get('error')}"
                attempt += 1
                continue

            raw_attempt_text = str(data.get("text") or "")
            parsed_candidate: dict[str, Any] | None = None
            try:
                if job.output_contract_version == "raw_text":
                    if not raw_attempt_text.strip():
                        raise ValueError("Empty text response from model")
                    parsed = {"text": raw_attempt_text}
                else:
                    parsed = extract_json_payload(raw_attempt_text)
                    parsed_candidate = parsed
                if validate_parsed is not None:
                    validate_parsed(job, parsed)
            except Exception as exc:
                last_err = f"validation_error: {exc}"
                print(f"  [{job.job_id} a{attempt}] VALIDATION_FAIL: {str(exc)[:220]}", flush=True)
                write(jdir / f"invalid_attempt_{attempt}.json", {"attempt": attempt, "error": str(exc)})
                conv_id = str(data.get("conversation_id") or "").strip()
                can_self_contain = isinstance(parsed_candidate, dict) or ("{" in raw_attempt_text and len(raw_attempt_text) <= 16000)
                if (conv_id or can_self_contain) and job.output_contract_version != "raw_text":
                    repaired = self._try_same_session_format_fix(
                        job=job,
                        jdir=jdir,
                        attempt=attempt,
                        conversation_id=conv_id or None,
                        validation_error=str(exc),
                        validate_parsed=validate_parsed,
                        previous_text=raw_attempt_text,
                        previous_parsed=parsed_candidate,
                    )
                    if repaired is not None:
                        parsed, fix_tid = repaired
                        tid = fix_tid or tid
                        print(f"  [{job.job_id} a{attempt}] FORMAT_FIX_OK task_id={tid}", flush=True)
                        write(
                            done_path,
                            {
                                "job_id": job.job_id,
                                "stage": job.stage,
                                "attempt": attempt,
                                "format_fixed": True,
                                "input_sha256": job.input_sha256,
                                "task_id": tid,
                                "model": safe_raw["model"],
                                "parsed": parsed,
                            },
                        )
                        return parsed
                attempt += 1
                continue

            routing_bits = []
            if upload_routing:
                routing_bits.append(f"routing={upload_routing}")
            if linked_drive_files:
                routing_bits.append(f"drive_links={len(linked_drive_files)}")
            routing_suffix = (" " + " ".join(routing_bits)) if routing_bits else ""
            print(f"  [{job.job_id} a{attempt}] DONE task_id={tid}{routing_suffix}", flush=True)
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

    def _try_same_session_format_fix(
        self,
        *,
        job: TransportJob,
        jdir: Path,
        attempt: int,
        conversation_id: str | None,
        validation_error: str,
        validate_parsed: Callable[[TransportJob, dict[str, Any]], None] | None,
        previous_text: str = "",
        previous_parsed: dict[str, Any] | None = None,
    ) -> tuple[dict[str, Any], str | None] | None:
        """Attempt ONE 0-attachment JSON repair with hard client-side timeout cap (default 300s).

        When the failed JSON is compact enough to inline (`<= 32 KB` parsed / `<= 16 KB` raw), run as a
        100% self-contained fresh Task chat (omitting `conversation_id`) so we completely bypass
        `gemini-web-mcp`'s `/app/<id>` reload race (`resp_cnt=0` 1200s hang & blank-chat drift).
        Only pass `conversation_id` when prior text had no extractable JSON (e.g. bare widget text).
        """
        self._check_shared_blocked()

        prev_block = ""
        if isinstance(previous_parsed, dict):
            prev_json = json.dumps(previous_parsed, ensure_ascii=False, separators=(",", ":"))
            if len(prev_json) <= 32000:
                prev_block = (
                    "\n\n【待修复的原始 JSON（请直接基于下方完整 JSON 修复全部问题，严禁遗漏任何有效条目）】\n"
                    f"```json\n{prev_json}\n```"
                )
        elif previous_text and "{" in previous_text and len(previous_text) <= 16000:
            prev_block = (
                "\n\n【待修复的原始输出（请直接基于下方内容修复格式与校验问题并输出完整严格 ```json 代码块）】\n"
                f"{previous_text}"
            )

        # Self-contained repair uses a clean fresh chat (`conversation_id=None`) to avoid Task-thread reload hangs.
        use_conv_id = None if prev_block else conversation_id
        if not use_conv_id and not prev_block:
            return None

        if use_conv_id and self._format_fix_settle_seconds > 0:
            self._sleep_interruptible(self._format_fix_settle_seconds)
        self._wait_submit_window(has_files=False, is_drive_upload=False)
        self._check_shared_blocked()

        if prev_block:
            fix_prompt = (
                "下面是一段未通过字段校验的 JSON 输出，请在不遗漏任何有效条目的前提下，"
                "直接基于下方原始 JSON 一次性修复全部校验问题，并重新输出单个完整、严格的 ```json 代码块"
                "（不要任何多余说明或树视图）：\n"
                f"{validation_error[:2600]}"
                f"{prev_block}"
            )
        else:
            fix_prompt = (
                "你上一条回复的 JSON 解析或字段校验失败，请在不遗漏任何有效条目的前提下，"
                "一次性修复以下全部问题并重新输出单个完整、严格的 ```json 代码块（不要任何多余说明或树视图）：\n"
                f"{validation_error[:2600]}"
            )

        fix_started = time.monotonic()
        fix_deadline = fix_started + self.format_fix_timeout_seconds
        submit_wait = 0 if self.workers > 1 else min(self.wait_seconds, max(1, int(self.format_fix_timeout_seconds)))
        args: dict[str, Any] = {
            "prompt": fix_prompt,
            "model": job.model,
            "wait_seconds": submit_wait,
        }
        if use_conv_id:
            args["conversation_id"] = use_conv_id
        try:
            data = self._call_tool_sync("gemini_run_task", args)
        except TransportBlockedError:
            raise
        except Exception as exc:
            if "blocked" in str(exc).lower():
                ev = sanitize_blocked_event(
                    stage=job.stage,
                    job_id=job.job_id,
                    tool_name="gemini_run_task",
                    raw_payload={"error": str(exc)},
                )
                write(jdir / "blocked_event.json", ev)
                raise self._record_blocked(
                    TransportBlockedError(f"HARD STOP: blocked during format_fix submit: {exc}", event=ev)
                ) from exc
            write(jdir / f"format_fix_failed_{attempt}.json", {"attempt": attempt, "error": str(exc)})
            return None

        self._check_blocked(data, stage=job.stage, job_id=job.job_id, tool_name="gemini_run_task", event_dir=jdir)
        tid = data.get("task_id")
        while data.get("status") in ("queued", "running"):
            self._check_shared_blocked()
            if not tid:
                return None
            rem = fix_deadline - time.monotonic()
            if rem <= 0:
                msg = (
                    f"format_fix timed out locally after {self.format_fix_timeout_seconds:.0f}s "
                    f"(task_id={tid}, used_conv={use_conv_id or 'new'}); rolling over to clean retry"
                )
                print(f"  [{job.job_id} a{attempt}] FORMAT_FIX_TIMEOUT: {msg}", flush=True)
                write(
                    jdir / f"format_fix_failed_{attempt}.json",
                    {"attempt": attempt, "task_id": tid, "error": msg, "timeout": True},
                )
                return None
            poll_wait = 0 if self.workers > 1 else min(self.wait_seconds, max(1, int(rem)))
            try:
                data = self._call_tool_sync("gemini_task_result", {"task_id": tid, "wait_seconds": poll_wait})
            except TransportBlockedError:
                raise
            except Exception as exc:
                if "blocked" in str(exc).lower():
                    ev = sanitize_blocked_event(
                        stage=job.stage,
                        job_id=job.job_id,
                        tool_name="gemini_task_result",
                        raw_payload={"error": str(exc), "task_id": tid},
                    )
                    write(jdir / "blocked_event.json", ev)
                    raise self._record_blocked(
                        TransportBlockedError(f"HARD STOP: blocked during format_fix poll: {exc}", event=ev)
                    ) from exc
                write(jdir / f"format_fix_failed_{attempt}.json", {"attempt": attempt, "error": str(exc)})
                return None
            self._check_blocked(data, stage=job.stage, job_id=job.job_id, tool_name="gemini_task_result", event_dir=jdir)
            if data.get("status") in ("queued", "running"):
                if time.monotonic() >= fix_deadline:
                    msg = (
                        f"format_fix timed out locally after {self.format_fix_timeout_seconds:.0f}s "
                        f"(task_id={tid}, used_conv={use_conv_id or 'new'}); rolling over to clean retry"
                    )
                    print(f"  [{job.job_id} a{attempt}] FORMAT_FIX_TIMEOUT: {msg}", flush=True)
                    write(
                        jdir / f"format_fix_failed_{attempt}.json",
                        {"attempt": attempt, "task_id": tid, "error": msg, "timeout": True},
                    )
                    return None
                if self.workers > 1 and self.poll_sleep > 0:
                    self._sleep_interruptible(min(self.poll_sleep, max(0.0, fix_deadline - time.monotonic())))

        returned_conv = str(data.get("conversation_id") or "").strip() or None
        write(
            jdir / f"raw_format_fix_{attempt}.json",
            {
                "job_id": job.job_id,
                "stage": job.stage,
                "attempt": attempt,
                "task_id": tid,
                "requested_conversation_id": use_conv_id,
                "conversation_id": returned_conv or use_conv_id,
                "conversation_drift": bool(returned_conv and use_conv_id and returned_conv != use_conv_id),
                "inlined_previous_context": bool(prev_block),
                "status": data.get("status"),
                "text": data.get("text") or "",
                "error": data.get("error"),
            },
        )
        if data.get("status") != "succeeded":
            return None
        try:
            parsed = extract_json_payload(data.get("text") or "")
            if validate_parsed is not None:
                validate_parsed(job, parsed)
            return parsed, tid
        except Exception as exc:
            write(jdir / f"format_fix_failed_{attempt}.json", {"attempt": attempt, "error": str(exc)})
            return None


class _PersistentMcpRpc:
    """Keep a single MCP stdio server subprocess alive across all concurrent jobs/polls in one session."""

    def __init__(
        self,
        *,
        workers: int = 1,
        min_interval: float | None = None,
        max_files: int | None = None,
    ) -> None:
        self.workers = max(1, int(workers))
        self.min_interval = None if min_interval is None else float(min_interval)
        self.max_files = None if max_files is None else max(MAX_ATTACHMENTS, int(max_files))
        self._proc = None
        self._io_lock = threading.Lock()
        self._stderr_tail: deque[str] = deque(maxlen=120)
        self._stderr_thread: threading.Thread | None = None

    def _drain_stderr(self, stream) -> None:
        try:
            for line in stream:
                self._stderr_tail.append(line.rstrip("\r\n"))
        except Exception:
            pass

    def _recent_stderr(self) -> str:
        return "\n".join(self._stderr_tail)[-1200:]

    def start(self) -> None:
        import subprocess

        if not MCP_PYTHON.is_file():
            raise TransportUnavailableError(f"MCP venv python missing: {MCP_PYTHON}")
        self._stderr_tail.clear()
        cmd = [
            str(MCP_PYTHON),
            "-B",
            "-X",
            "utf8",
            str(Path(__file__).resolve()),
            "--mcp-session-stdio",
            "--workers",
            str(self.workers),
        ]
        if self.min_interval is not None:
            cmd.extend(["--min-interval", str(self.min_interval)])
        if self.max_files is not None and self.max_files > MAX_ATTACHMENTS:
            cmd.extend(["--max-files", str(self.max_files)])
        self._proc = subprocess.Popen(
            cmd,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            errors="replace",
            bufsize=1,
        )
        if self._proc.stderr is not None:
            self._stderr_thread = threading.Thread(
                target=self._drain_stderr,
                args=(self._proc.stderr,),
                name="mcp-stderr-drain",
                daemon=True,
            )
            self._stderr_thread.start()
        ready = self._proc.stdout.readline().strip() if self._proc.stdout else ""
        if ready != "MCP_SESSION_READY":
            if self._stderr_thread is not None:
                self._stderr_thread.join(timeout=1.0)
            err = self._recent_stderr()
            self.close()
            raise TransportUnavailableError(f"Persistent MCP session failed to start (got={ready!r}): {err[:400]}")

    def call(self, tool_name: str, arguments: dict[str, Any]) -> dict[str, Any]:
        with self._io_lock:
            if self._proc is None or self._proc.stdin is None or self._proc.stdout is None:
                raise TransportUnavailableError("MCP session not started")
            req = json.dumps({"tool": tool_name, "arguments": arguments}, ensure_ascii=False)
            self._proc.stdin.write(req + "\n")
            self._proc.stdin.flush()
            line = self._proc.stdout.readline()
            if not line:
                if self._stderr_thread is not None:
                    self._stderr_thread.join(timeout=1.0)
                err = self._recent_stderr()
                raise TransportUnavailableError(f"Persistent MCP session closed unexpectedly: {err[:400]}")
        resp = json.loads(line)
        if resp.get("_rpc_error"):
            raise RuntimeError(resp["_rpc_error"])
        return resp["result"]

    def close(self) -> None:
        with self._io_lock:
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


def build_mcp_server_env(
    *,
    workers: int = 1,
    min_interval: float | None = None,
    max_files: int | None = None,
    base_env: Mapping[str, str] | None = None,
    mcp_config_path: Path | None = None,
) -> dict[str, str]:
    """Construct subprocess env for gemini_web_mcp serve without clobbering user env vars."""
    workers = max(1, int(workers))
    env = resolve_gemini_mcp_env(base_env=base_env, mcp_config_path=mcp_config_path)
    drive_on = is_drive_enabled(env)
    env["GEMINI_MCP_WORKERS"] = str(workers)
    # Never clobber explicit GEMINI_MCP_MIN_INTERVAL already set in caller env / config.
    if not str(env.get("GEMINI_MCP_MIN_INTERVAL") or "").strip():
        if min_interval is not None:
            effective_interval = float(min_interval)
        elif drive_on:
            effective_interval = DRIVE_CONCURRENT_MIN_INTERVAL
        else:
            effective_interval = CONCURRENT_MIN_INTERVAL if workers > 1 else DEFAULT_MIN_PACE_SECONDS
        env["GEMINI_MCP_MIN_INTERVAL"] = str(effective_interval)
    if max_files is not None and int(max_files) > MAX_ATTACHMENTS:
        existing_max = int(env.get("GEMINI_MCP_MAX_FILES") or MAX_ATTACHMENTS)
        env["GEMINI_MCP_MAX_FILES"] = str(max(existing_max, int(max_files)))
        existing_drive_max = int(env.get("GEMINI_MCP_DRIVE_MAX_FILES") or max(existing_max, int(max_files)))
        env["GEMINI_MCP_DRIVE_MAX_FILES"] = str(max(existing_drive_max, int(max_files)))
    env["PYTHONUTF8"] = "1"
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    return env


def _mcp_server_params(
    *,
    workers: int = 1,
    min_interval: float | None = None,
    max_files: int | None = None,
):
    from mcp import StdioServerParameters

    env = build_mcp_server_env(workers=workers, min_interval=min_interval, max_files=max_files)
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


def _serve_persistent_mcp_stdio(
    *,
    workers: int = 1,
    min_interval: float | None = None,
    max_files: int | None = None,
) -> None:
    """Worker entrypoint executed under MCP_PYTHON to hold one ClientSession for all parent RPC calls."""
    import asyncio
    import sys
    from mcp import ClientSession
    from mcp.client.stdio import stdio_client

    async def _loop() -> None:
        params = _mcp_server_params(workers=workers, min_interval=min_interval, max_files=max_files)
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
        w = 1
        mi = None
        mf = None
        if "--workers" in sys.argv:
            i = sys.argv.index("--workers")
            if i + 1 < len(sys.argv):
                w = max(1, int(sys.argv[i + 1]))
        if "--min-interval" in sys.argv:
            i = sys.argv.index("--min-interval")
            if i + 1 < len(sys.argv):
                mi = float(sys.argv[i + 1])
        if "--max-files" in sys.argv:
            i = sys.argv.index("--max-files")
            if i + 1 < len(sys.argv):
                mf = int(sys.argv[i + 1])
        _serve_persistent_mcp_stdio(workers=w, min_interval=mi, max_files=mf)

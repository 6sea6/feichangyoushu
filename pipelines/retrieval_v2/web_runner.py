"""Lazy-loaded Web Gemini transport adapter with single-channel lock and blocked=true hard stop.

Strictly transport-only: never reads answer databases, never builds math prompts, never parses
business verdicts. Pure sync tools can run without `mcp` or `asyncio` installed.
"""
from __future__ import annotations

from collections import deque
from contextlib import contextmanager
from concurrent.futures import ThreadPoolExecutor, as_completed
from dataclasses import dataclass, field
import hashlib
import json
import os
from pathlib import Path
import re
import threading
import time
from typing import Any, Callable

from common import GEMINI_LOCK, digest, lock, read, write

MCP_SERVER_DIR = Path(r"D:\agent\mcp\gemini-web-mcp")
MCP_PYTHON = MCP_SERVER_DIR / ".venv/Scripts/python.exe"
MAX_ATTACHMENTS = 10
DEFAULT_MIN_PACE_SECONDS = 9.0
CONCURRENT_MIN_INTERVAL = 20.0
CONCURRENT_UPLOAD_SPACING = 20.0
CONCURRENT_POLL_SLEEP = 3.0
DEFAULT_WAIT_SECONDS = 90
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
        rate_limit_backoff: tuple[float, ...] = RATE_LIMIT_BACKOFF,
        transient_backoff: tuple[float, ...] = TRANSIENT_BACKOFF,
        tool_caller: Callable[[str, dict[str, Any]], dict[str, Any]] | None = None,
    ) -> None:
        self.lock_path = Path(lock_path)
        self.workers = max(1, int(workers))
        if min_pace_seconds is None:
            self.min_pace_seconds = DEFAULT_MIN_PACE_SECONDS if self.workers == 1 else 1.0
        else:
            self.min_pace_seconds = max(0.0, float(min_pace_seconds))
        if upload_spacing is None:
            self._upload_spacing = CONCURRENT_UPLOAD_SPACING if self.workers > 1 else 0.0
        else:
            self._upload_spacing = max(0.0, float(upload_spacing))
        self.poll_sleep = max(0.0, float(poll_sleep))
        self.wait_seconds = wait_seconds
        self.rate_limit_backoff = tuple(rate_limit_backoff)
        self.transient_backoff = tuple(transient_backoff)
        self._tool_caller = tool_caller
        self._last_submit_ts = 0.0
        self._next_upload_at = 0.0
        self._rate_limit_until = 0.0
        self._state_lock = threading.Lock()
        self._tool_lock = threading.Lock()
        self._session_rpc: _PersistentMcpRpc | None = None
        self._session_active = False
        self._checked_models: set[str] = set()
        self._blocked_error: TransportBlockedError | None = None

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

    def _wait_submit_window(self, *, has_files: bool) -> None:
        with self._state_lock:
            if self._blocked_error is not None:
                raise self._blocked_error
            now = time.monotonic()
            target = max(now, self._rate_limit_until)
            if self._last_submit_ts > 0 and self.min_pace_seconds > 0:
                target = max(target, self._last_submit_ts + self.min_pace_seconds)
            if has_files and self.workers > 1 and self._upload_spacing > 0:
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

        mcp_min_interval = CONCURRENT_MIN_INTERVAL if self.workers > 1 else self.min_pace_seconds
        with lock(
            self.lock_path,
            legacy_init=False,
            metadata={"consumer": "package_v2_web_runner", "workers": self.workers},
        ):
            rpc_ctx = (
                _PersistentMcpRpc(workers=self.workers, min_interval=mcp_min_interval)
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
                self._wait_submit_window(has_files=bool(files_list))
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
                        f"【上次输出校验失败，请修正以下具体问题后重新输出{retry_target}】\n"
                        f"{last_err[:800]}"
                    )
                submit_wait = 0 if self.workers > 1 else self.wait_seconds
                args: dict[str, Any] = {
                    "prompt": submit_prompt,
                    "model": job.model,
                    "wait_seconds": submit_wait,
                }
                if files_list:
                    args["files"] = files_list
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

            # Non-blocked upload rate limit: shared cooldown + adaptive upload stagger, do not burn validation attempts.
            if _is_upload_rate_limited(data):
                if rl_attempt < len(self.rate_limit_backoff):
                    delay = self.rate_limit_backoff[rl_attempt]
                    rl_attempt += 1
                    with self._state_lock:
                        now = time.monotonic()
                        self._rate_limit_until = max(self._rate_limit_until, now + delay)
                        if self.workers > 1 and delay > 0:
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

            try:
                if job.output_contract_version == "raw_text":
                    raw_txt = str(data.get("text") or "")
                    if not raw_txt.strip():
                        raise ValueError("Empty text response from model")
                    parsed = {"text": raw_txt}
                else:
                    parsed = extract_json_payload(data.get("text") or "")
                if validate_parsed is not None:
                    validate_parsed(job, parsed)
            except Exception as exc:
                last_err = f"validation_error: {exc}"
                print(f"  [{job.job_id} a{attempt}] VALIDATION_FAIL: {str(exc)[:220]}", flush=True)
                write(jdir / f"invalid_attempt_{attempt}.json", {"attempt": attempt, "error": str(exc)})
                attempt += 1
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
    """Keep a single MCP stdio server subprocess alive across all concurrent jobs/polls in one session."""

    def __init__(self, *, workers: int = 1, min_interval: float | None = None) -> None:
        self.workers = max(1, int(workers))
        self.min_interval = (
            (CONCURRENT_MIN_INTERVAL if self.workers > 1 else DEFAULT_MIN_PACE_SECONDS)
            if min_interval is None
            else float(min_interval)
        )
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
        self._proc = subprocess.Popen(
            [
                str(MCP_PYTHON),
                "-B",
                "-X",
                "utf8",
                str(Path(__file__).resolve()),
                "--mcp-session-stdio",
                "--workers",
                str(self.workers),
                "--min-interval",
                str(self.min_interval),
            ],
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


def _mcp_server_params(*, workers: int = 1, min_interval: float | None = None):
    from mcp import StdioServerParameters

    workers = max(1, int(workers))
    if min_interval is None:
        min_interval = CONCURRENT_MIN_INTERVAL if workers > 1 else DEFAULT_MIN_PACE_SECONDS
    env = dict(os.environ)
    env["GEMINI_MCP_PROXY"] = DEFAULT_PROXY
    env["GEMINI_MCP_WORKERS"] = str(workers)
    env["GEMINI_MCP_MIN_INTERVAL"] = str(min_interval)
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


def _serve_persistent_mcp_stdio(*, workers: int = 1, min_interval: float | None = None) -> None:
    """Worker entrypoint executed under MCP_PYTHON to hold one ClientSession for all parent RPC calls."""
    import asyncio
    import sys
    from mcp import ClientSession
    from mcp.client.stdio import stdio_client

    async def _loop() -> None:
        params = _mcp_server_params(workers=workers, min_interval=min_interval)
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
        if "--workers" in sys.argv:
            i = sys.argv.index("--workers")
            if i + 1 < len(sys.argv):
                w = max(1, int(sys.argv[i + 1]))
        if "--min-interval" in sys.argv:
            i = sys.argv.index("--min-interval")
            if i + 1 < len(sys.argv):
                mi = float(sys.argv[i + 1])
        _serve_persistent_mcp_stdio(workers=w, min_interval=mi)

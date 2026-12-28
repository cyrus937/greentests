"""Tests of the greentests_core package, run against an installed wheel."""

from __future__ import annotations

import json
import os
import shutil
import signal
import subprocess
import sys
import threading
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timedelta, timezone
from pathlib import Path

import greentests_core as core
import pytest

FLASK_APP = Path(__file__).parents[3] / "tests" / "fixtures" / "python-flask-app"


@pytest.fixture
def project(tmp_path: Path) -> Path:
    root = tmp_path / "project"
    shutil.copytree(FLASK_APP, root)
    core.init(root)
    core.index(root)
    return root


def test_init_creates_the_configuration(tmp_path: Path):
    config = Path(core.init(tmp_path, name="demo", languages=["py", "TypeScript"]))
    assert config == tmp_path.resolve() / ".greentests" / "config.toml"
    content = config.read_text(encoding="utf-8")
    assert 'name = "demo"' in content
    assert "python" in content and "typescript" in content


def test_index_reports_what_changed(project: Path):
    again = core.index(project)
    assert again.files_indexed == again.files_skipped == 3
    assert again.symbols_extracted == 0

    clean = core.index(str(project), clean=True)
    assert clean.files_skipped == clean.files_failed == 0
    assert clean.symbols_extracted == core.status(project).symbol_count > 0
    assert clean.errors == []


def test_unreadable_file_is_reported(project: Path):
    (project / "latin1.py").write_bytes(b"name = '\xe9'\n")
    report = core.index(project)
    assert report.files_failed == 1
    path, message = report.errors[0]
    assert path.endswith("latin1.py") and message


def test_search_returns_typed_results(project: Path):
    results = core.search(project, "authenticate", limit=3)
    assert 0 < len(results) <= 3
    assert [r.score for r in results] == sorted((r.score for r in results), reverse=True)

    first = results[0]
    assert first.match_source == "full_text"
    assert "authenticate" in first.symbol.name
    assert first.symbol.language == "python"
    source = (project / first.symbol.file_path).read_text(encoding="utf-8").splitlines()
    assert first.symbol.name in source[first.symbol.start_line - 1]
    assert first.symbol.qualified_name in repr(first)


def test_search_works_from_a_subdirectory(project: Path):
    assert core.search(project / "src", "authenticate")


def test_filters(project: Path):
    classes = core.symbols(project, kind="class")
    assert classes and {s.kind for s in classes} == {"class"}
    assert {s.file_path for s in core.symbols(project, path_prefix="src/auth")} == {"src/auth.py"}
    assert core.symbols(project, language="rust") == []
    found = core.search(project, "user", kind="class", language="py")
    assert found and {r.symbol.kind for r in found} == {"class"}


def test_status(project: Path):
    status = core.status(project)
    assert Path(status.root) == project.resolve()
    assert status.file_count == 3
    assert status.languages == ["python"]
    assert isinstance(status.last_indexed, datetime)
    assert datetime.now(timezone.utc) - status.last_indexed < timedelta(minutes=5)


def test_searches_from_several_threads(project: Path):
    with ThreadPoolExecutor(8) as pool:
        counts = list(pool.map(lambda _: len(core.search(project, "user")), range(16)))
    assert len(set(counts)) == 1 and counts[0] > 0


def test_index_from_several_threads(project: Path):
    expected = core.status(project).symbol_count
    with ThreadPoolExecutor(4) as pool:
        reports = list(pool.map(lambda _: core.index(project, clean=True), range(4)))
    assert {r.symbols_extracted for r in reports} == {expected}
    assert core.status(project).symbol_count == expected


@pytest.mark.skipif(sys.platform != "linux", reason="reads /proc")
def test_searches_do_not_pile_up_threads(project: Path):
    before = len(os.listdir("/proc/self/task"))
    for _ in range(50):
        core.search(project, "user")
    assert len(os.listdir("/proc/self/task")) <= before + 5


@pytest.mark.skipif(sys.platform == "win32", reason="needs POSIX signals and locks")
@pytest.mark.parametrize("interrupt", [False, True])
def test_signal_while_waiting_for_another_run(project: Path, interrupt: bool):
    import fcntl

    lock = open(  # noqa: SIM115 (closed by the timer)
        project / ".greentests" / "index" / "index.lock", "w"
    )
    fcntl.flock(lock, fcntl.LOCK_EX)
    # Closing the file releases the lock.
    release = threading.Timer(0.6, lock.close)

    def handler(*_):
        if interrupt:
            raise KeyboardInterrupt

    previous = signal.signal(signal.SIGALRM, handler)
    signal.setitimer(signal.ITIMER_REAL, 0.2)
    release.start()
    try:
        if interrupt:
            with pytest.raises(KeyboardInterrupt):
                core.index(project)
            assert not lock.closed
        else:
            assert core.index(project).files_skipped == 3
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, previous)
        release.join()


def test_missing_path_inside_a_project(project: Path, monkeypatch: pytest.MonkeyPatch):
    monkeypatch.chdir(project)
    with pytest.raises(FileNotFoundError):
        core.index("typo", clean=True)
    assert core.status(project).file_count == 3


def test_errors(tmp_path: Path, project: Path):
    with pytest.raises(FileNotFoundError):
        core.init(tmp_path / "missing")

    empty = tmp_path / "empty"
    empty.mkdir()
    with pytest.raises(core.ProjectNotFoundError):
        core.index(empty)

    config = Path(core.init(empty))
    assert core.status(empty).file_count == 0
    assert core.status(empty).last_indexed is None
    with pytest.raises(core.IndexNotReadyError):
        core.search(empty, "x")

    config.write_text("[llm]\nmax_tokens = 0\n")
    with pytest.raises(core.ConfigError, match="max_tokens"):
        core.index(empty)
    assert issubclass(core.ConfigError, core.GreenTestsError)

    with pytest.raises(ValueError, match="cobol"):
        core.search(project, "x", language="cobol")
    with pytest.raises(ValueError, match="kind"):
        core.symbols(project, kind="gadget")
    with pytest.raises(ValueError, match="empty"):
        core.search(project, "  ")
    for limit in (0, 1001):
        with pytest.raises(ValueError, match="limit"):
            core.search(project, "x", limit=limit)


@pytest.mark.parametrize("query", ["authenticate", "user", "create user", "login(", "token"])
def test_same_results_as_the_command_line(project: Path, query: str):
    cli = shutil.which("greentests")
    if cli is None:
        pytest.skip("greentests CLI not found in PATH")
    output = subprocess.run(
        [cli, "search", query, "--format", "json"],
        cwd=project,
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    expected = [symbol["id"] for symbol in json.loads(output)]
    assert [r.symbol.id for r in core.search(project, query)] == expected


def test_supported_languages():
    assert {"python", "typescript"} <= set(core.supported_languages())

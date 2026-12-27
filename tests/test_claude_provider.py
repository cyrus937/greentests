"""Tests for the Claude provider and the generation CLI setup, without network access."""

from __future__ import annotations

import argparse
import inspect
import logging
import re
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest

from testforge_ai import cli_gen
from testforge_ai.generator.providers.claude import (
    DEFAULT_MODEL,
    VALID_EFFORTS,
    ClaudeProvider,
    LlmConfigurationError,
    LlmRefusalError,
    LlmTruncatedError,
)

REPO_ROOT = Path(__file__).resolve().parents[1]

_CREDENTIAL_ENV_VARS = (
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_PROFILE",
    "ANTHROPIC_FEDERATION_RULE_ID",
    "ANTHROPIC_ORGANIZATION_ID",
    "ANTHROPIC_IDENTITY_TOKEN",
    "ANTHROPIC_IDENTITY_TOKEN_FILE",
    "ANTHROPIC_SERVICE_ACCOUNT_ID",
    "ANTHROPIC_WORKSPACE_ID",
)


# ── Fakes ───────────────────────────────────────────────────────────


class _FakeMessages:
    def __init__(self, response: Any = None, error: Exception | None = None):
        self.response = response
        self.error = error
        self.calls: list[dict[str, Any]] = []

    def create(self, **kwargs: Any) -> Any:
        self.calls.append(kwargs)
        if self.error is not None:
            raise self.error
        return self.response


def _response(
    text: str = "def test_x():\n    assert 1 == 1\n",
    stop_reason: str = "end_turn",
    model: str = DEFAULT_MODEL,
    category: str | None = None,
    iterations: list[Any] | None = None,
) -> SimpleNamespace:
    content = [SimpleNamespace(type="thinking", thinking="")]
    if text:
        content.append(SimpleNamespace(type="text", text=text))
    return SimpleNamespace(
        content=content,
        stop_reason=stop_reason,
        stop_details=SimpleNamespace(category=category) if category else None,
        model=model,
        usage=SimpleNamespace(input_tokens=10, output_tokens=20, iterations=iterations),
    )


def _provider_with(
    response: Any = None, error: Exception | None = None, **kwargs: Any
) -> tuple[ClaudeProvider, _FakeMessages]:
    provider = ClaudeProvider(**kwargs)
    messages = _FakeMessages(response, error)
    provider._client = SimpleNamespace(beta=SimpleNamespace(messages=messages))
    return provider, messages


@pytest.fixture(params=["no-config-dir", "empty-config-dir"])
def no_credentials(
    request: pytest.FixtureRequest, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    """Environment where the Anthropic SDK can resolve no credentials at all.

    Two variants: no config directory at all (the SDK silently finds nothing),
    and ANTHROPIC_CONFIG_DIR pointing at a directory without a profile (the
    SDK raises CredentialsError when the client is created).
    """
    for name in _CREDENTIAL_ENV_VARS:
        monkeypatch.delenv(name, raising=False)
    monkeypatch.setenv("HOME", str(tmp_path / "home"))
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path / "home" / ".config"))
    if request.param == "empty-config-dir":
        monkeypatch.setenv("ANTHROPIC_CONFIG_DIR", str(tmp_path / "anthropic-config"))
    else:
        monkeypatch.delenv("ANTHROPIC_CONFIG_DIR", raising=False)


# ── Request shape ───────────────────────────────────────────────────


def test_default_model_is_current():
    assert ClaudeProvider().model_name == "claude-opus-5-5"


def test_request_uses_effort_and_no_sampling_params():
    provider, messages = _provider_with(_response(), effort="medium")

    provider.generate("write tests", max_tokens=1234)

    call = messages.calls[0]
    assert call["model"] == "claude-opus-5-5"
    assert call["max_tokens"] == 1234
    assert call["output_config"] == {"effort": "medium"}
    assert call["thinking"] == {"type": "adaptive"}
    assert call["fallbacks"] == "default"
    assert "temperature" not in call
    assert "top_p" not in call


def test_returns_only_text_blocks():
    provider, _ = _provider_with(_response(text="code"))
    assert provider.generate("p") == "code"


def test_request_matches_installed_sdk_signature():
    """Every keyword we send must exist on the real SDK method."""
    anthropic = pytest.importorskip("anthropic")
    params = inspect.signature(anthropic.resources.beta.Messages.create).parameters

    provider, messages = _provider_with(_response())
    provider.generate("p")

    unknown = set(messages.calls[0]) - set(params)
    assert not unknown, f"Parameters not accepted by the SDK: {unknown}"


def test_invalid_effort_rejected():
    with pytest.raises(ValueError, match="effort"):
        ClaudeProvider(effort="extreme")


# ── Stop reasons ────────────────────────────────────────────────────


def test_refusal_raises():
    provider, _ = _provider_with(_response(text="", stop_reason="refusal", category="cyber"))
    with pytest.raises(LlmRefusalError, match="cyber"):
        provider.generate("p")


def test_truncated_response_raises_instead_of_returning_partial_code():
    provider, _ = _provider_with(_response(text="def test_x(", stop_reason="max_tokens"))
    with pytest.raises(LlmTruncatedError, match="max_tokens=100"):
        provider.generate("p", max_tokens=100)


def test_thinking_only_truncation_raises():
    """Thinking used the whole budget: no text at all must not count as success."""
    provider, _ = _provider_with(_response(text="", stop_reason="max_tokens"))
    with pytest.raises(LlmTruncatedError):
        provider.generate("p")


# ── API errors ──────────────────────────────────────────────────────


def _api_error(kind: str, status: int, message: str) -> Exception:
    anthropic = pytest.importorskip("anthropic")
    httpx2 = pytest.importorskip("httpx2")
    request = httpx2.Request("POST", "https://api.anthropic.com/v1/messages")
    response = httpx2.Response(status, request=request)
    error_class = getattr(anthropic, kind)
    return error_class(message, response=response, body=None)


@pytest.mark.parametrize(
    ("kind", "status", "expected"),
    [
        ("BadRequestError", 400, "llm.model"),
        ("NotFoundError", 404, "llm.model"),
        ("AuthenticationError", 401, "credentials"),
        ("PermissionDeniedError", 403, "credentials"),
    ],
)
def test_errors_affecting_every_request_become_configuration_errors(
    kind: str, status: int, expected: str
):
    error = _api_error(kind, status, "thinking.type: adaptive is not supported")
    provider, _ = _provider_with(error=error, model="claude-3-5-sonnet-20241022")
    with pytest.raises(LlmConfigurationError, match=expected):
        provider.generate("p")


def test_prompt_too_long_is_not_a_configuration_error():
    """Specific to one large symbol: the other symbols must still be tried."""
    anthropic = pytest.importorskip("anthropic")
    error = _api_error("BadRequestError", 400, "prompt is too long: 1200000 tokens > 1000000")
    provider, _ = _provider_with(error=error)
    with pytest.raises(anthropic.BadRequestError):
        provider.generate("p")


def test_server_errors_are_not_configuration_errors():
    anthropic = pytest.importorskip("anthropic")
    error = _api_error("InternalServerError", 500, "overloaded")
    provider, _ = _provider_with(error=error)
    with pytest.raises(anthropic.InternalServerError):
        provider.generate("p")


# ── Fallback detection ──────────────────────────────────────────────


def test_fallback_detected_from_usage_iterations(caplog: pytest.LogCaptureFixture):
    response = _response(
        model="claude-opus-4-8",
        iterations=[SimpleNamespace(type="message"), SimpleNamespace(type="fallback_message")],
    )
    provider, _ = _provider_with(response)
    with caplog.at_level(logging.INFO):
        provider.generate("p")
    assert "fallback" in caplog.text


def test_different_model_id_without_fallback_is_not_reported(caplog: pytest.LogCaptureFixture):
    """An alias resolving to a full id is not a fallback."""
    response = _response(model="claude-opus-5-5-full-id", iterations=None)
    provider, _ = _provider_with(response, model="claude-opus-latest")
    with caplog.at_level(logging.INFO):
        provider.generate("p")
    assert "fallback" not in caplog.text


# ── Credentials ─────────────────────────────────────────────────────


@pytest.mark.usefixtures("no_credentials")
def test_missing_credentials_fail_fast_with_clear_message():
    pytest.importorskip("anthropic")
    with pytest.raises(LlmConfigurationError, match="ANTHROPIC_API_KEY"):
        ClaudeProvider().check_credentials()


@pytest.mark.usefixtures("no_credentials")
def test_custom_api_key_env_is_used(monkeypatch: pytest.MonkeyPatch):
    pytest.importorskip("anthropic")
    monkeypatch.setenv("MY_TEAM_CLAUDE_KEY", "sk-test")

    provider = ClaudeProvider(api_key_env="MY_TEAM_CLAUDE_KEY")
    provider.check_credentials()  # does not raise
    assert provider._get_client().api_key == "sk-test"


def test_empty_custom_api_key_env_does_not_fall_back_to_another_key(
    monkeypatch: pytest.MonkeyPatch,
):
    """A configured variable that is empty must not silently bill ANTHROPIC_API_KEY."""
    pytest.importorskip("anthropic")
    monkeypatch.delenv("MY_TEAM_CLAUDE_KEY", raising=False)
    monkeypatch.setenv("ANTHROPIC_API_KEY", "sk-personal")

    with pytest.raises(LlmConfigurationError, match="MY_TEAM_CLAUDE_KEY"):
        ClaudeProvider(api_key_env="MY_TEAM_CLAUDE_KEY").check_credentials()


def test_default_api_key_env_still_allows_other_credentials(monkeypatch: pytest.MonkeyPatch):
    """api_key_env = ANTHROPIC_API_KEY (the default) keeps the SDK's normal resolution."""
    pytest.importorskip("anthropic")
    monkeypatch.delenv("ANTHROPIC_API_KEY", raising=False)
    monkeypatch.setenv("ANTHROPIC_AUTH_TOKEN", "token")

    ClaudeProvider(api_key_env="ANTHROPIC_API_KEY").check_credentials()  # does not raise


@pytest.mark.usefixtures("no_credentials")
def test_missing_custom_api_key_env_is_named_in_the_error():
    pytest.importorskip("anthropic")
    with pytest.raises(LlmConfigurationError, match="MY_TEAM_CLAUDE_KEY"):
        ClaudeProvider(api_key_env="MY_TEAM_CLAUDE_KEY").check_credentials()


# ── cli_gen setup ───────────────────────────────────────────────────


@pytest.mark.parametrize("value", ["0", "-5"])
def test_cli_rejects_non_positive_max_tokens(value: str):
    with pytest.raises(argparse.ArgumentTypeError):
        cli_gen._positive_int(value)


def test_build_llm_rejects_zero_budget(monkeypatch: pytest.MonkeyPatch):
    """0 must not be silently replaced by the default budget."""
    pytest.importorskip("anthropic")
    monkeypatch.setenv("ANTHROPIC_API_KEY", "sk-test")
    with pytest.raises(LlmConfigurationError, match="max_tokens"):
        cli_gen.build_llm("claude", max_tokens=0)


def test_unknown_provider_is_a_configuration_error():
    with pytest.raises(LlmConfigurationError, match="Unknown provider"):
        cli_gen.build_llm("nope")


def test_unimplemented_provider_is_a_configuration_error():
    with pytest.raises(LlmConfigurationError, match="not implemented"):
        cli_gen.build_llm("openai")


@pytest.mark.usefixtures("no_credentials")
def test_cli_gen_exits_with_config_code_before_reading_the_index(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path, capsys: pytest.CaptureFixture[str]
):
    """No credentials: exit code 3, without touching the (missing) index."""
    pytest.importorskip("anthropic")
    missing_project = tmp_path / "does-not-exist"
    monkeypatch.setattr(
        sys,
        "argv",
        ["cli_gen", "--project", str(missing_project), "--target", "anything"],
    )

    assert cli_gen.main() == cli_gen.CONFIG_ERROR_EXIT_CODE
    err = capsys.readouterr().err
    assert "Anthropic credentials" in err
    assert "ANTHROPIC_API_KEY" in err
    assert ".testforge" not in err  # failed before the bridge looked for the index


# ── Python / Rust constants stay in sync ────────────────────────────


def _rust_source(relative: str) -> str:
    return (REPO_ROOT / relative).read_text(encoding="utf-8")


def test_valid_efforts_match_rust_config():
    source = _rust_source("crates/testforge-core/src/config.rs")
    match = re.search(r"pub const VALID_EFFORTS: \[&str; \d+\] = \[([^\]]*)\];", source)
    assert match, "VALID_EFFORTS not found in config.rs"
    rust_values = tuple(re.findall(r'"([^"]+)"', match.group(1)))
    assert rust_values == VALID_EFFORTS


def test_config_error_exit_code_matches_rust():
    source = _rust_source("crates/testforge-core/src/python_env.rs")
    match = re.search(r"pub const PYTHON_CONFIG_ERROR_EXIT_CODE: i32 = (\d+);", source)
    assert match, "PYTHON_CONFIG_ERROR_EXIT_CODE not found in python_env.rs"
    assert int(match.group(1)) == cli_gen.CONFIG_ERROR_EXIT_CODE


def test_default_model_matches_rust_config():
    source = _rust_source("crates/testforge-core/src/config.rs")
    match = re.search(r'pub const DEFAULT_LLM_MODEL: &str = "([^"]+)";', source)
    assert match
    assert match.group(1) == DEFAULT_MODEL


# ── TestGenerator ───────────────────────────────────────────────────


def _project_with_index(root: Path) -> Path:
    index_dir = root / ".testforge" / "index"
    index_dir.mkdir(parents=True)
    (index_dir / "testforge.db").touch()
    return root


def test_test_generator_uses_configured_model_and_effort(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
):
    from testforge_ai.generator.engine import TestGenerator

    pytest.importorskip("anthropic")
    monkeypatch.setenv("ANTHROPIC_API_KEY", "sk-test")
    generator = TestGenerator(
        _project_with_index(tmp_path), model="claude-sonnet-5-5", effort="low"
    )

    assert generator.provider.model_name == "claude-sonnet-5-5"
    assert generator.provider.effort == "low"


@pytest.mark.usefixtures("no_credentials")
def test_test_generator_fails_fast_without_credentials(tmp_path: Path):
    from testforge_ai.generator.engine import TestGenerator

    pytest.importorskip("anthropic")
    with pytest.raises(LlmConfigurationError):
        TestGenerator(_project_with_index(tmp_path / "project"))


def test_generate_for_file_does_not_swallow_configuration_errors(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
):
    """A configuration error must surface, not turn into an empty result list."""
    from testforge_ai.bridge import SymbolInfo
    from testforge_ai.generator.engine import TestGenerator

    pytest.importorskip("anthropic")
    monkeypatch.setenv("ANTHROPIC_API_KEY", "sk-test")
    generator = TestGenerator(_project_with_index(tmp_path))

    symbol = SymbolInfo(
        name="add",
        qualified_name="add",
        kind="function",
        language="python",
        file_path="calc.py",
        start_line=1,
        end_line=2,
        source="def add(a, b):\n    return a + b\n",
    )
    monkeypatch.setattr(generator.bridge, "get_symbols_in_file", lambda _path: [symbol])
    monkeypatch.setattr(generator.bridge, "get_all_symbols", lambda: [symbol])

    def reject(**_kwargs: Any) -> str:
        raise LlmConfigurationError("Model 'x' was not found")

    monkeypatch.setattr(generator.provider, "generate", reject)

    with pytest.raises(LlmConfigurationError):
        generator.generate_for_file("calc.py")

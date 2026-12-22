"""Tests for the Claude provider, without network access."""

from __future__ import annotations

import inspect
import logging
from types import SimpleNamespace
from typing import Any

import pytest

from testforge_ai.generator.providers.claude import (
    DEFAULT_MODEL,
    ClaudeProvider,
    LlmRefusalError,
)


class _FakeMessages:
    def __init__(self, response: Any):
        self.response = response
        self.calls: list[dict[str, Any]] = []

    def create(self, **kwargs: Any) -> Any:
        self.calls.append(kwargs)
        return self.response


def _response(
    text: str = "def test_x():\n    assert 1 == 1\n",
    stop_reason: str = "end_turn",
    model: str = DEFAULT_MODEL,
    category: str | None = None,
) -> SimpleNamespace:
    return SimpleNamespace(
        content=[
            SimpleNamespace(type="thinking", thinking=""),
            SimpleNamespace(type="text", text=text),
        ],
        stop_reason=stop_reason,
        stop_details=SimpleNamespace(category=category) if category else None,
        model=model,
        usage=SimpleNamespace(input_tokens=10, output_tokens=20),
    )


def _provider_with(response: Any, **kwargs: Any) -> tuple[ClaudeProvider, _FakeMessages]:
    provider = ClaudeProvider(**kwargs)
    messages = _FakeMessages(response)
    provider._client = SimpleNamespace(beta=SimpleNamespace(messages=messages))
    return provider, messages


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


def test_refusal_raises():
    provider, _ = _provider_with(_response(text="", stop_reason="refusal", category="cyber"))
    with pytest.raises(LlmRefusalError, match="cyber"):
        provider.generate("p")


def test_truncation_logs_warning(caplog: pytest.LogCaptureFixture):
    provider, _ = _provider_with(_response(stop_reason="max_tokens"))
    with caplog.at_level(logging.WARNING):
        provider.generate("p", max_tokens=100)
    assert "truncated" in caplog.text


def test_invalid_effort_rejected():
    with pytest.raises(ValueError, match="effort"):
        ClaudeProvider(effort="extreme")


def test_request_matches_installed_sdk_signature():
    """Every keyword we send must exist on the real SDK method."""
    anthropic = pytest.importorskip("anthropic")
    params = inspect.signature(anthropic.resources.beta.Messages.create).parameters

    provider, messages = _provider_with(_response())
    provider.generate("p")

    unknown = set(messages.calls[0]) - set(params)
    assert not unknown, f"Parameters not accepted by the SDK: {unknown}"

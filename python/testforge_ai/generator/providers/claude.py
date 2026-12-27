"""
Anthropic Claude LLM provider for test generation.

Handles client setup, request formatting and response parsing for the
Claude Messages API.

Current Claude models no longer accept sampling parameters such as
``temperature``: output depth is controlled with ``effort`` instead, and
thinking is adaptive (the model decides how much to reason).
"""

from __future__ import annotations

import logging
import os
from typing import Any

logger = logging.getLogger(__name__)

# Default model for test generation.
DEFAULT_MODEL = "claude-opus-5-5"

# Default reasoning effort. Test generation is code work, where higher
# effort pays off; lower it in the config to reduce cost.
DEFAULT_EFFORT = "high"

VALID_EFFORTS = ("low", "medium", "high", "xhigh", "max")

# Thinking tokens count against max_tokens, so leave room for them.
DEFAULT_MAX_TOKENS = 16000

# Server-side fallback: if the model declines a request for policy reasons,
# the API retries it on the model's default fallback inside the same call.
_FALLBACK_BETA = "server-side-fallback-2026-07-01"

_DEFAULT_SYSTEM_PROMPT = (
    "You are an expert software engineer specializing in writing "
    "comprehensive, well-structured tests. Output only code."
)


class LlmRefusalError(RuntimeError):
    """Raised when the model (and its fallback) declined the request."""


class LlmTruncatedError(RuntimeError):
    """Raised when the response hit ``max_tokens`` before it was complete."""


class LlmConfigurationError(RuntimeError):
    """Raised for a setup problem that affects every request (e.g. no credentials)."""


class ClaudeProvider:
    """
    LLM provider backed by the Anthropic Claude API.

    Parameters
    ----------
    api_key : str or None
        Anthropic API key. If None, the SDK resolves credentials itself
        (``ANTHROPIC_API_KEY``, ``ANTHROPIC_AUTH_TOKEN`` or an
        ``ant auth login`` profile).
    model : str
        Model identifier. Defaults to :data:`DEFAULT_MODEL`.
    effort : str
        Reasoning effort: ``low``, ``medium``, ``high``, ``xhigh`` or ``max``.
    api_key_env : str or None
        Name of an environment variable holding the API key
        (``llm.api_key_env`` in the config). Used when ``api_key`` is None.
    """

    def __init__(
        self,
        api_key: str | None = None,
        model: str = DEFAULT_MODEL,
        effort: str = DEFAULT_EFFORT,
        api_key_env: str | None = None,
    ):
        if effort not in VALID_EFFORTS:
            raise ValueError(
                f"Unknown effort '{effort}'. Valid: {', '.join(VALID_EFFORTS)}"
            )

        self._api_key_env = api_key_env
        # A dedicated variable was configured (not the SDK's own default) but
        # is empty: refuse to fall back silently to other credentials, which
        # could bill a different key than the one the project chose.
        self._missing_configured_key: str | None = None
        if api_key is None and api_key_env:
            api_key = os.environ.get(api_key_env) or None
            if api_key is None and api_key_env != "ANTHROPIC_API_KEY":
                self._missing_configured_key = api_key_env

        self._api_key = api_key
        self._model = model
        self._effort = effort
        self._client: Any | None = None

    def _get_client(self) -> Any:
        """Lazy-initialize the Anthropic client."""
        if self._client is None:
            if self._missing_configured_key:
                raise LlmConfigurationError(
                    f"llm.api_key_env is set to '{self._missing_configured_key}' but that "
                    "environment variable is empty. Set it, or remove llm.api_key_env "
                    "to use the default Anthropic credentials."
                )
            try:
                import anthropic
            except ImportError as exc:
                raise ImportError(
                    "anthropic package required. Install with: pip install anthropic"
                ) from exc

            credentials_error = getattr(anthropic, "CredentialsError", anthropic.AnthropicError)
            try:
                if self._api_key:
                    self._client = anthropic.Anthropic(api_key=self._api_key)
                else:
                    self._client = anthropic.Anthropic()
            except credentials_error as exc:
                # e.g. ANTHROPIC_CONFIG_DIR / ANTHROPIC_PROFILE pointing at a
                # profile that does not exist.
                raise LlmConfigurationError(
                    f"Anthropic credentials could not be loaded ({exc}). {self._credentials_hint()}"
                ) from exc
            logger.debug("Anthropic client initialized (model=%s)", self._model)

        return self._client

    def check_credentials(self) -> None:
        """
        Fail fast with a clear message when no credentials can be found.

        Raises
        ------
        LlmConfigurationError
            If neither an API key, an auth token nor a credential provider
            (``ant auth login`` profile, workload identity) is available.
        """
        client = self._get_client()
        if (
            getattr(client, "api_key", None) is None
            and getattr(client, "auth_token", None) is None
            and getattr(client, "credentials", None) is None
        ):
            raise LlmConfigurationError(
                f"No Anthropic credentials found. {self._credentials_hint()}"
            )

    def _credentials_hint(self) -> str:
        if self._api_key_env and self._api_key_env != "ANTHROPIC_API_KEY":
            return f"Set {self._api_key_env} (llm.api_key_env), or run `ant auth login`."
        return "Set ANTHROPIC_API_KEY, or run `ant auth login`."

    def generate(
        self,
        prompt: str,
        max_tokens: int = DEFAULT_MAX_TOKENS,
        system: str | None = None,
    ) -> str:
        """
        Generate a completion from the Claude API.

        Parameters
        ----------
        prompt : str
            The user message / prompt.
        max_tokens : int
            Maximum output tokens, thinking included.
        system : str or None
            Optional system prompt override.

        Returns
        -------
        str
            The generated text response.

        Raises
        ------
        LlmRefusalError
            If the request was declined for policy reasons.
        LlmTruncatedError
            If the response stopped at ``max_tokens``: the generated code
            would be incomplete (or empty, if thinking used the whole budget).
        """
        client = self._get_client()

        logger.info(
            "Calling Claude API (model=%s, effort=%s, max_tokens=%d)",
            self._model,
            self._effort,
            max_tokens,
        )

        try:
            message = client.beta.messages.create(
                model=self._model,
                max_tokens=max_tokens,
                system=system or _DEFAULT_SYSTEM_PROMPT,
                thinking={"type": "adaptive"},
                output_config={"effort": self._effort},
                betas=[_FALLBACK_BETA],
                fallbacks="default",
                messages=[{"role": "user", "content": prompt}],
            )
        except Exception as exc:
            config_error = _as_configuration_error(exc, self._model)
            if config_error is not None:
                raise config_error from exc
            raise

        if message.stop_reason == "refusal":
            details = getattr(message, "stop_details", None)
            category = getattr(details, "category", None) if details else None
            raise LlmRefusalError(
                f"The model declined to generate tests (category: {category or 'unknown'})."
            )

        if message.stop_reason == "max_tokens":
            raise LlmTruncatedError(
                f"Response truncated at max_tokens={max_tokens} (thinking included); "
                "increase llm.max_tokens or pass --max-tokens."
            )

        text_parts = [block.text for block in message.content if block.type == "text"]
        result = "\n".join(text_parts)

        if _served_by_fallback(message):
            logger.info("Request served by fallback model %s", message.model)

        logger.info(
            "Response received (%d chars, %d input tokens, %d output tokens)",
            len(result),
            message.usage.input_tokens,
            message.usage.output_tokens,
        )

        return result

    @property
    def model_name(self) -> str:
        return self._model

    @property
    def effort(self) -> str:
        return self._effort


def _served_by_fallback(message: Any) -> bool:
    """True when a server-side fallback model produced (part of) the answer.

    Relies on the usage iterations reported by the API rather than comparing
    model ids, which can legitimately differ (aliases resolve to full ids).
    """
    usage = getattr(message, "usage", None)
    iterations = getattr(usage, "iterations", None) or []
    return any(getattr(entry, "type", None) == "fallback_message" for entry in iterations)


def _as_configuration_error(exc: Exception, model: str) -> LlmConfigurationError | None:
    """Map API errors that would hit every request to a configuration error.

    An invalid key (401), a key without access (403), an unknown model (404)
    or a request the model rejects (400, e.g. a model that does not support
    adaptive thinking or effort) will fail the same way for every symbol, so
    the caller should stop instead of retrying. A prompt that is too long is
    specific to one symbol and is not mapped.
    """
    try:
        import anthropic
    except ImportError:
        return None

    message = str(getattr(exc, "message", None) or exc)
    if isinstance(exc, anthropic.AuthenticationError | anthropic.PermissionDeniedError):
        return LlmConfigurationError(
            f"The Anthropic API rejected the credentials ({message}). "
            "Check your API key or `ant auth login` profile."
        )
    if isinstance(exc, anthropic.NotFoundError):
        return LlmConfigurationError(
            f"Model '{model}' was not found ({message}). Check llm.model in config.toml."
        )
    if isinstance(exc, anthropic.BadRequestError):
        if "too long" in message.lower():
            return None
        return LlmConfigurationError(
            f"The API rejected the request for model '{model}' ({message}). "
            "Check llm.model in config.toml: test generation needs a model that "
            "supports adaptive thinking and effort."
        )
    return None

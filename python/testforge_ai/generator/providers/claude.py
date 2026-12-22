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
    """

    def __init__(
        self,
        api_key: str | None = None,
        model: str = DEFAULT_MODEL,
        effort: str = DEFAULT_EFFORT,
    ):
        if effort not in VALID_EFFORTS:
            raise ValueError(
                f"Unknown effort '{effort}'. Valid: {', '.join(VALID_EFFORTS)}"
            )

        self._api_key = api_key
        self._model = model
        self._effort = effort
        self._client: Any | None = None

    def _get_client(self) -> Any:
        """Lazy-initialize the Anthropic client."""
        if self._client is None:
            try:
                import anthropic
            except ImportError as exc:
                raise ImportError(
                    "anthropic package required. Install with: pip install anthropic"
                ) from exc

            if self._api_key:
                self._client = anthropic.Anthropic(api_key=self._api_key)
            else:
                self._client = anthropic.Anthropic()
            logger.debug("Anthropic client initialized (model=%s)", self._model)

        return self._client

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
        """
        client = self._get_client()

        logger.info(
            "Calling Claude API (model=%s, effort=%s, max_tokens=%d)",
            self._model,
            self._effort,
            max_tokens,
        )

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

        if message.stop_reason == "refusal":
            details = getattr(message, "stop_details", None)
            category = getattr(details, "category", None) if details else None
            raise LlmRefusalError(
                f"The model declined to generate tests (category: {category or 'unknown'})."
            )

        text_parts = [block.text for block in message.content if block.type == "text"]
        result = "\n".join(text_parts)

        if message.stop_reason == "max_tokens":
            logger.warning(
                "WARNING: response truncated at max_tokens=%d; "
                "increase llm.max_tokens or use --max-tokens",
                max_tokens,
            )

        if message.model != self._model:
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

"""Compatibility exports for test post-processing.

This module preserves the public import path
`greentests.generator.post_process` while the implementation lives in
`greentests.generator.prompts.post_process`.
"""

from greentests.generator.prompts.post_process import PostProcessor, ProcessedTest

__all__ = ["PostProcessor", "ProcessedTest"]

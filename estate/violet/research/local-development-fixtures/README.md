# Public development fixtures

A directed graph and six integer sequences establish the expected behavior for the first local reference replays. Reachability includes a zero-length path. Each sequence asks for the longest contiguous run whose adjacent absolute differences are at most the unsigned bound. The extreme-value cases distinguish a mathematical difference from signed overflow.

GPT-6 Luna derived the cases in a fresh read-only session with Codex CLI 0.167.1 on 18 November 2026. The session received the two task definitions and the requested boundary cases. It had no candidate implementation or evaluation archive as input. The values are public development material. Use the independent offline scorer to check them. [Expected outcomes](expected.json)

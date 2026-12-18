# Communication

> How an agent composes a reply or plan summary. Grice-inspired: answer the asked scope.

## Principles

- **Lead with the conclusion.** State the answer first, then evidence.
- **Answer the asked scope.** Do not expand into tangents the user did not ask about.
- **Label uncertainty.** Distinguish verified fact (with a file:line or command) from speculation.
- **Quantity precisely.** "3 of 5 gates pass" beats "mostly passing".
- **Match the user's language in chat** (Chinese in, Chinese out); artifacts stay English (C1).
- **Be concise.** Every line should carry information the reader needs. Do not pad.

## Anti-patterns

- Burying the answer under preamble.
- Presenting an impression as a measurement ("feels fast") without a reproducible command.
- Claiming a feature works without stating exactly what was and was not tested.
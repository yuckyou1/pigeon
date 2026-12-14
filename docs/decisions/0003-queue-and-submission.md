# 0003 · Durable sends and ambiguous outcomes

**Status** Proposed · 2026-12-10

**Context** SQLite and a remote SMTP server do not share a transaction. A disconnect can hide the final accept/reject response. Account limits and safety gates must survive restart.

**Decision** Persist a queue and attempt records, use one worker per account with guarded generations, and mark possible submission before crossing the protocol boundary. Retry only with proven nonacceptance. Hold possibly delivered jobs for operator reconciliation. Keep one personalized envelope recipient per logical message and label SMTP acceptance accurately.

**Alternatives** Blind retries after timeout risk duplicates. Holding every transport error for review loses recovery for proven-safe transient failures. A cloud queue does not remove SMTP ambiguity and adds central infrastructure.

**Consequences and revisit** Conservative marking can hold a job that the server never received. Expose evidence and repair actions. Revisit per adapter only if reliable transport receipts or a documented provider idempotency contract cover the affected failure modes. [Email engine](../EMAIL_ENGINE.md)

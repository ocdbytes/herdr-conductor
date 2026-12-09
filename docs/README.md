# herdr-conductor

A shared context layer for the coding agents in a Herdr workspace.

- [Usage](usage.md)
- [Components](components.md)
- [Protocol](protocol.md)
- [Benchmark](benchmark.md)

## Flow

```mermaid
sequenceDiagram
    participant A as Agent A
    participant C as herdr-conductor
    participant B as Agent B

    B->>C: hook start
    C-->>B: bucket instructions + open entries
    A->>C: write decision "reserve() raises OutOfStock" --scope src/stock/*
    B->>C: hook tool: Edit src/stock/checkout.py
    C-->>B: blocked once, with the decision in full
    B->>C: hook tool: Edit src/stock/checkout.py
    C-->>B: allowed
    B->>C: hook stop
    Note over C: final message stored, B's claims closed
```

## Terms

| Term | Meaning |
|---|---|
| Workspace | A Herdr workspace. Agents run in its panes. |
| Bucket | A named pool of shared context in a workspace: its entries and the agents that share them. A workspace usually has one, `main`. |
| Member | An agent in a bucket. An agent belongs to at most one bucket. |
| Entry | One piece of shared context: a kind, a one-line title, a statement, and a scope. |
| Scope | The paths an entry covers, like `src/api/*`. `*` means the whole bucket. |
| Turn | One round of an agent working on a prompt. It ends when the agent stops and waits for input. |
| Delivery | A record that an agent got an entry, as a title or in full. |

## Entry kinds

| Kind | Written when an agent |
|---|---|
| `decision` | makes a choice other code has to follow, like a function signature. Needs a reason. |
| `finding` | learns something that wasn't obvious and took effort to work out. |
| `claim` | is about to change some files. Ends with the agent's turn, when its pane closes, or after a time limit (4 hours by default). |
| `open` | leaves work unfinished, or has a question for another agent. |
| `doc` | points others at a document, like a plan. The user can also write these from the pane. |

Entries are never edited. A correction is a new entry that replaces the old
one, and the old one is closed.

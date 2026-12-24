# Built for LLMs

An LLM writes plausible Rust quickly. Left alone, it also invents a slightly different architecture every time: a query in a handler here, a `utils.rs` there, a third way to return an error. It all compiles, so nothing pushes back.

foli-lint pushes back. It turns your architecture from advice in a prompt into **a strict framework the code has to satisfy**.

## What the framework gives a model

**One place for everything.** Where does this query go? In the feature's `sql/`, called from its `store.rs`. With a single right answer, there is less to decide and less to get wrong.

**Small, predictable context.** To change a use case, open `workflow.rs`. To change a request body, open `http/model.rs`. A model can find the right file without reading the whole repository, and every feature it has seen explains the next one.

**A check it can't argue with.** Instructions in a prompt can be missed or forgotten in a long session. The linter resolves real types through the compiler, so renaming an import or hiding a call behind an alias doesn't get around it.

**Findings that say what to do.** A finding points at the exact code and usually proposes the fix:

```text
error: handler extracts aggregate application state `notes_api::state::AppState`
  --> src/notes/http/handler.rs:30:24
   |
30 | pub(crate) fn probe(_: State<crate::state::AppState>) {}
   |                        ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = help: extract the specific dependency (for example, `State<Sessions>`) and implement `FromRef` for it
```

**Everything in one run.** Layout, workflow and compiler findings arrive together, so a model can plan one round of fixes instead of discovering problems one by one.

**Exceptions that stay visible.** Layout and workflow exceptions need a written reason, and the linter reports them once they are no longer needed.

You benefit too: reviews can focus on what the code does, because where it lives is already settled.

## Set it up

Add this to your `AGENTS.md` or `CLAUDE.md`:

```markdown
After changing Rust code, run `cargo foli-lint` and fix every error it reports.
Fix the cause. Do not add an exception or an `allow` without asking.
```

For Claude Code and other agents that support skills, copy [`skills/foli-lint`](https://github.com/foli-ag/foli-lint/tree/main/skills/foli-lint) into your project. It teaches the layout up front, so the first draft is closer to passing.

The loop is then simple:

1. The model writes a feature.
2. `cargo foli-lint` reports every finding.
3. The model applies the fixes and runs it again until it passes.

## What it doesn't do

A clean run means the code has the right shape, not that it does the right thing. Keep your tests: the linter doesn't run queries, send requests or judge your business rules. If the code doesn't compile, you get the layout findings and the compiler's own errors first; the other checks need code that builds. [Rule coverage](coverage.md) lists what each check can miss.

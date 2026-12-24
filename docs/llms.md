# Coding agents

When you ask a coding agent to add an endpoint, tell it how the endpoint should behave. Let foli-lint check where the code goes and how the pieces fit together.

## Give the agent a way to check its work

Add a short instruction to your project’s `AGENTS.md` or `CLAUDE.md`:

```markdown
After changing Rust code, run `cargo foli-lint` from the project root.
Fix the cause of each error. Ask before adding an exception or an `allow`.
Run the relevant application tests and report anything you couldn't verify.
```

Make sure the agent’s shell has the [same tools and environment](index.md#install-from-cratesio) as yours. In a [workspace or monorepo](architecture.md#workspaces-and-monorepos), tell the agent which app to check and where to run the command.

For agents that support skills, the [foli-lint skill](https://github.com/foli-ag/foli-lint/tree/main/skills/foli-lint) includes a worked example and short guides to the files an agent needs for each task.

## Give it a concrete task

For example, try this in the [notes API](anatomy.md):

> Add `GET /notes/{id}`. Return the same JSON object as `POST /notes`, or a 404 problem if the note doesn’t exist. Test both cases and check that the generated OpenAPI document describes them.

If the agent extracts `State<AppState>`, `foli::handler_state` can point it to the narrower dependency. In this example, `State<NotesWorkflow>` is enough. The agent can reuse the existing `FromRef` implementation instead of passing the whole app to a helper.

## Review the behavior

A handler can pass the linter and still return the wrong note. Read the tests: do they create two notes and ask for the second one? Does a missing ID return 404 rather than an empty success? Is the endpoint mounted on the router that the server actually uses?

[Rule coverage](coverage.md) explains what the linter can see. If the code doesn’t compile, ask the agent to fix that and rerun the linter before treating the review as complete.

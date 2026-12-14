# task_create

Creates a task inside a phase, in a project's first phase, or standalone (in
no project) when neither `phaseId` nor `projectId` is given.

**What happens depends on your scope.** With `write` the task is created and
returned. With only `propose` **nothing is created**: the full intent is
recorded as a pending change and you get back a `changeId` for a human to
approve or reject. Do not assume the task exists after a proposed call.

## Parameters

| Name | Type | Required | Notes |
|---|---|---|---|
| `phaseId` | uuid | no | The phase to create the task in. |
| `projectId` | uuid | no | Without `phaseId`: the project's first phase. Must be live. |
| `title` | string | yes | Non-empty. |
| `body` | string | no | Describe the problem, scope, source and verification criteria. |
| `priority` | integer | yes | 0 urgent, 1 high, 2 normal, 3 low, 4 someday. |
| `status` | string | yes | `open`. MCP creates unassigned tasks. |

Search first with `task_search` to avoid duplicates. After an applied create,
use the returned entity ID and `task_update` with `personEmail` to assign it.
Verify with `task_get`. Attach the PR with `artifact_add` when available.

## Returns

Applied: `{"status":"applied","entity":{…task…}}`.
Proposed: `{"status":"proposed","changeId":"…"}`.

## Example

```json
{"jsonrpc":"2.0","id":6,"method":"tools/call",
 "params":{"name":"task_create",
           "arguments":{"phaseId":"…","title":"wire the MCP surface","priority":1,"status":"open","body":"Verify read-only access cannot mutate tasks."}}}
```

Required scope: `propose` or `write`.

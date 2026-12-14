# task_update

Changes a task's status, or reassigns it. Give **either** `status` **or** one of
`personEmail` / `agentLabel` in a single call — not both at once.

With only the `propose` scope the task is left untouched and a pending change is
recorded instead; the task must already exist, so a bad `taskId` still errors.

## Parameters

| Name | Type | Required | Notes |
|---|---|---|---|
| `taskId` | uuid | yes | |
| `status` | string | no | Depends on the track (below). |
| `manualReason` | string | no | Why the work is finished with nothing to point at. |

| `personEmail` | string | no | Assign to a person by email. |
| `agentLabel` | string | no | Assign to the newest active token with this label. |

Passing neither `status` nor an assignee unassigns the task.

Read the latest task and `GET /api/user/tracks` before moving it.
Engineering work with a change goes from `open` to `in_progress` to `shipped`.
Design may enter `research` and goes through `handoff` before shipping.
Work without a change ends at `completed`. Use `blocked` for a dependency,
then `in_progress` on resumption. Intake alone creates `triage` tasks.

Attach a PR or commit for engineering delivery and a Figma link for design
handoff. Reserve `manualReason` for work genuinely lacking an artifact.

## Returns

`{"status":"applied","entity":{…task…}}` or `{"status":"proposed","changeId":"…"}`.

## Example — start work

```json
{"jsonrpc":"2.0","id":7,"method":"tools/call",
 "params":{"name":"task_update",
           "arguments":{"taskId":"7c9e…","status":"in_progress"}}}
```

Required scope: `propose` or `write`.

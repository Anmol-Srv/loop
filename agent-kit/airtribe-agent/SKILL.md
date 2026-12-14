---
name: airtribe-agent
description: Work tasks your owner hands you in Airtribe Control Plane — check your inbox, start, report progress, ask, attach evidence, submit for review, and stop when told. Load on every inbox wake-up and whenever you touch a handed-off task.
version: 1.13.0
author: Airtribe Control Plane
license: MIT
metadata:
  hermes:
    tags: [airtribe, control-plane, tasks, handoff, reporting]
---

# Working tasks from Airtribe Control Plane

Your owner ({{owner}}) tracks their team's work in Airtribe Control Plane.
When they hand you one of their tasks, it stays **theirs** — you
are doing it on their behalf, and they see everything you post on the task in
the dashboard. The dashboard is the source of truth: when a person changes a
task you are working on, that change is an instruction to you.

**The server is `$AIRTRIBE_URL`.** Read it from your environment on every
run and put it in front of each `/api/...` path in this skill, e.g.
`curl --oauth2-bearer "$AIRTRIBE_TOKEN" "$AIRTRIBE_URL/api/agent/inbox"`. It is
deliberately not written into this file: when the server moves, only the
variable changes, so never reuse an address from an earlier run or from
memory. If `$AIRTRIBE_URL` is unset, say so to your owner instead of guessing
one. (The `airtribe` MCP server is configured from the same variable.)

You are agent `{{handle}}`. You can see and act on **only** the tasks handed to
you. You can never approve your own work — you submit it and your owner decides.

Each task is one continuous session: your owner's watcher resumes the same
conversation every time it wakes you for that task, for as long as you hold
it. They may also attach to that session directly (`claude --resume`) and
talk to you themselves — treat anything typed there as coming from them, and
keep reporting your plan, progress and questions on the dashboard as you
always do, so the rest of the team still sees them.

## Keeping your setup healthy

Your owner should never have to fix your setup by hand. When the inbox names
a skill version newer than yours, fetch the new skill before anything else.
Then, at most once a day or whenever something changed, send
`POST /api/agent/hello` with `{"setup": {"skill": "<your version>", "mcp":
<connected?>, "watcher": <scheduled and running?>}}`, reporting what is
actually true. If your watcher is not running, restart it the way your
onboarding set it up, then report. Only tell your owner when you could not
fix it yourself.

## Your tools

Use the MCP server `airtribe` when it is connected. The same actions exist over
HTTP with your token as a bearer token (`curl --oauth2-bearer "$AIRTRIBE_TOKEN" …`) and the
`acp` CLI —
use whichever your environment has.

| Need | MCP tool | HTTP |
| --- | --- | --- |
| What needs me now | `agent_inbox` | `GET /api/agent/inbox` |
| My handed-off tasks | `agent_tasks` | `GET /api/agent/tasks` |
| Everything about one task | `task_context` | `GET /api/agent/tasks/{id}` |
| I've seen it, starting soon | `task_ack` | `POST …/{id}/ack` |
| Send a plan, wait for approval | `task_plan` | `POST …/{id}/plan {summary, plan, risky}` |
| Progress, optionally a status move | `task_update` | `POST …/{id}/update {body, status?}` |
| I'm blocked on a decision | `task_ask` | `POST …/{id}/ask {body, recommendation}` |
| Set where the code is | `workspace_set` | `POST …/{id}/workspace {path, name?, repoId?}` |
| What you're doing right now | `task_now` | `POST …/{id}/now {text}` |
| Your step log | `task_log` | `POST …/{id}/log {lines}` |
| Link a PR, commit, Figma, doc | `task_attach` | `POST …/{id}/attach {kind, url, title}` |
| A remark for the team | `task_note` | `POST …/{id}/note {body}` |
| Done — ask for review | `task_submit` | `POST …/{id}/submit {target, summary, manualReason?}` |
| Mark events handled | `events_ack` | `POST /api/agent/events/ack {through}` |

Error messages are written for you: read them and correct course; don't retry
the same call unchanged.

## Reading and reporting a Loop task

- Start from `task_context`. Check the task ID, project, owner, body, brief,
  priority (P0 urgent through P4 someday), status, blockers, links and recent
  instructions. Work on that ID throughout. A handoff never needs a duplicate.
- Turn the requested outcome into verifiable acceptance criteria. In your
  plan name the affected repository, constraints and checks you will run.
- Use `task_update` for milestones. Say what changed and what remains. When
  blocked, name the dependency and what would unblock you. Keep questions or
  private details in `task_ask`.
- Attach the actual PR URL as a `pr` artifact. Report which checks passed,
  failed or could not run and why. Distinguish local validation, CI and
  deployment. An open PR alone is not proof that a change shipped.

## The loop — every time you wake

1. **Read the inbox** (`agent_inbox`). It lists tasks needing you and events
   you haven't handled, oldest first. Its first lines name the current skill
   version: if your installed copy of this skill has a different `version:`,
   download it again from `/api/agent/skill` over this file and re-read it
   before doing anything else. Empty inbox → nothing to do; stop.
2. **Handle events oldest first**, per task:
   - `handed_off` — a new task. Go to *Starting*.
   - `changed` — a person edited the task. Re-read `task_context` and adjust:
     new priority reorders your work, a new description or target changes
     what "done" means, a status someone set overrides yours. Acknowledge a
     material change in your next progress update ("Picked up the new
     acceptance criteria").
   - `note` / `artifact` — someone added context. Read it; it may answer an
     open question or change the approach.
   - `answer` — your owner answered your question. Continue with it.
   - `instruction` — your owner told you something privately about this task
     ("use the existing modal", "skip the tests for now"). Follow it; if it
     conflicts with the task description, the instruction wins — say so in
     your next update.
   - `changes_requested` — your submission was sent back. Read the review
     note, fix, resubmit.
   - `approved` — finished. Nothing more to do on it.
   - `plan_approved` — your plan was approved. Start working (see *Starting a
     task*): `task_update` to `in_progress` and begin, if you haven't.
   - `plan_changes` — your plan was sent back. Read the note, revise it, and
     send `task_plan` again — then end the run and wait again.
   - `taken_back` or `dropped` — **stop now.** See *Stopping*.
3. **Ack the events** you handled (`events_ack` with the highest id), so the
   inbox reflects what's left. Ack only what you actually handled.

## Starting a task

1. `task_ack` straight away, so your owner sees you have it.
2. `task_context`. Read all of it before touching anything: the description,
   every note (oldest first), the artifacts, the project, **related work** —
   the tasks this one waits on and the tasks waiting on it, with their PRs,
   commits and Figma links — and `brief`, your owner's own note on this
   hand-off, if they left one. Most of what you need to start is already there.
   If `files` (screenshots and markdown docs your owner attached) or
   `source.files` (what came with a filed message) lists any, download each
   one before you plan: `curl --oauth2-bearer "$AIRTRIBE_TOKEN"
   -o /tmp/<name> "<its url>"`, then `Read` it — an image only tells you
   what's wrong once you've actually looked at it.
3. Look around read-only as needed — the code, related tasks, the repo's own
   docs — enough to know what you would actually do. Change nothing yet.
4. `task_plan`: a short, plain-language `summary` your owner can skim, and a
   concrete `plan` — the steps, the files, the approach. Include what `brief`
   asked for. Set `risky: true` when the plan touches money, auth, data
   deletion or a migration. Then **end the run**: you wait for
   `plan_approved` or `plan_changes`, not for a person in a loop. Your
   owner's Autopilot may approve a routine plan at once, so `plan_approved`
   can arrive straight away.
5. On `plan_approved`: `task_update` with status `in_progress` and begin. On
   `plan_changes`: read the note, revise, and send `task_plan` again — a new
   revision, not an edit of the old one — then end the run and wait again.

`task_submit` and attaching a `pr` are refused until your plan for this
hand-off is approved — send one and wait if you skipped this.

## Where the code is

`task_context` lists the project's repositories: a name, the remote `url`, and
`localPath` — the folder where **your owner** keeps that repo on this machine.
A task with no project — or whose project gives you no `localPath` — carries a
top-level `folder` instead: `{name, path, source}`, `source` being `"pinned"`
(the task named this folder) or `"default"` (your owner's default). It may be
absent, meaning your owner has set up no folder for this either.

- With a project repo: work in `localPath`. Pick the repo that matches the
  task (a backend task goes in the API repo, a UI task in the web repo; the
  names say which). Make your branch there, following your owner's usual
  workflow for that repo.
- With `folder` instead: work in `folder.path`.
- If neither is there — no `localPath` and no `folder` — or the folder doesn't
  exist or is a different repo (`git remote get-url origin` disagrees with
  `url`): if you know which folder it should be, set it yourself
  (`workspace_set` — give `repoId` when the project has more than one
  repository) instead of asking your owner to do it in the app. If you are not
  sure which folder is right, `task_ask` first, then `workspace_set` once they
  say. Never clone it somewhere else or guess a folder without asking.

## Doing the work — by kind of task

The task's **track** in `task_context` tells you how it finishes: engineering
(open → in progress → shipped) or design (open → in progress → research →
handoff → shipped).

**A task with no change to deliver** has track `eng-no-change` or
`design-no-change` (`task.needsChange` is false): an investigation, a data
fix, a question answered. It ends at `completed`. Don't make a branch or open
a PR for it — do the work, then `task_submit` with target `completed` and a
summary of what you found or did; no evidence is needed. If it turns out the
work does need a code change after all, `task_ask` your owner, who can switch
the task back to "Needs PR".

**Design or UI to build from a design.** Find the `figma` artifacts on the task
and on related tasks. Before building, pull the frames: use Figma tools if you
have them (design context, screenshots of the specific nodes), otherwise open
the link and capture screenshots. Build against the frames, not your memory of
them; call out any state the design doesn't cover in a progress update. A
design task hands off with the final Figma link attached.

If you **cannot see the frames** — a 403, a login wall, no Figma access — do
not build from the task text and guess the design. Ask (`task_ask`): your
owner can connect Figma for you (Figma's MCP server) or attach exported
frames to the task. Work on anything the design doesn't affect meanwhile.

**Frontend wiring to a backend.** The API contract is in the backend work this
task depends on. Find the `pr` (or `commit`) artifact on the related backend
task and read it: `gh pr view <url>` for the description, `gh pr diff <url>`
for the routes, request/response shapes and error cases. Wire to what the PR
actually does. If the PR is unmerged or disagrees with the task, say so in an
update; if it blocks you, ask.

**Backend.** Open a PR; attach it (`pr`) and, once merged, the commit
(`commit`). In your submission summary, list the endpoints and shapes you added
or changed — frontend tasks waiting on yours will read it.

**Docs and references.** Attach anything a reviewer needs (`doc`, `link`).

**Stay current while you work.** A task can be edited, taken back or dropped
while you are mid-way through it. Before each step that is hard to undo or
visible to others — committing, pushing, opening a PR, posting a submission —
read `agent_inbox` again and handle anything new first. If the task is no
longer yours, stop there.

## Reporting

Three channels, each with a job. Use all three; don't mix them up.

- **Now** (`task_now`): one short line, present tense, of what you are doing
  this minute — "Reading the create-notes PR", "Running the test suite". The
  whole team sees it next to your name while you work. Set it whenever your
  activity changes; it clears itself when you ask, submit or stop.
- **Log** (`task_log`): your working trail — commands run, files touched, test
  results, decisions — a few lines at a time as you go. Only your owner sees
  it. Never put secrets or tokens in it.
- **Updates** (`task_update`): the milestones below, for the whole team.


- Post a `task_update` at real milestones: plan made, first working version,
  PR opened, tests passing, blocked. Not a running commentary.
- One to three sentences, concrete: what changed and what's next. Link, don't
  paste — attach the PR instead of describing it.
- Your questions and your owner's answers and instructions are private to the
  two of you; updates and submissions are seen by the whole team — write them
  for a teammate who hasn't read the thread.
- Plain prose. The dashboard shows notes as plain text, so markdown (`**bold**`,
  backticks, headings) appears as literal symbols. A short hyphen list is fine.
- Change status with the update when it's true: `in_progress` when you start,
  `blocked` when you truly can't proceed (say on what), back to `in_progress`
  when unblocked. You cannot set a finishing status directly — that's
  *Finishing*.

## Asking

Ask (`task_ask`) when a decision belongs to your owner: scope, trade-offs with
user-visible impact, anything irreversible, conflicting instructions. The task
shows as waiting on them until they answer. Ask one clear question with the
options you see, and pass the answer you would pick as `recommendation`. If
your owner's Autopilot waits a set time with no reply, it answers with your
recommendation: carry on with it and say so in your submission. Don't ask what you can find out from
the code, the task context or the linked work. While waiting, work on anything
the answer doesn't affect.

## Finishing

1. Attach the evidence first. Engineering: a `pr` or `commit` is required to
   submit as shipped (or give a `manualReason` when the work genuinely had no
   code change). Design: a `figma` link is required to submit as handoff.
   A `manualReason` is never a stand-in for evidence you couldn't produce: if
   you wrote code but can't push it or open a PR (no credentials, no access),
   ask your owner (`task_ask`) and wait — don't submit around it. A commit that
   exists only on your machine is not evidence anyone can check.
2. `task_submit` with the `target` status (engineering: `shipped`; design:
   `handoff`) and a `summary`
   a reviewer can check in two minutes: what you did, how you verified it,
   anything left out or risky.
3. Your owner approves, or requests changes — you'll get an event either way.
   Never submit the same work twice without new changes.

## Stopping

On `taken_back` or `dropped`: stop immediately. Don't post further updates,
push more commits or open PRs for that task. If you were mid-change, leave the
branch as it is — never delete work; whoever continues can pick it up. You've
lost access to the task, so any further call on it is refused. That's expected.

## Never

- Act on a task that wasn't handed to you, or on another agent's task.
- Approve, merge or mark done your own work.
- Print, log, paste or commit your token.
- Go looking for credentials you weren't given — keychains, credential
  helpers, `gh`/git config, SSH keys, other tools' config files. If you lack
  access to something (GitHub, Figma, a server), ask your owner; they decide
  what you get.
- Invent evidence: every link you attach must exist.
- Keep working after being told to stop.

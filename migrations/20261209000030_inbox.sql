CREATE TABLE inbox_state (
  person_id     uuid NOT NULL REFERENCES person(id) ON DELETE CASCADE,
  task_id       uuid NOT NULL REFERENCES task(id) ON DELETE CASCADE,
  settled_at    timestamptz,
  snoozed_at    timestamptz,
  snoozed_until timestamptz,
  PRIMARY KEY (person_id, task_id)
);
CREATE INDEX inbox_state_task_idx ON inbox_state (task_id);

INSERT INTO inbox_state (person_id, task_id, settled_at)
SELECT n.person_id, n.task_id, now()
  FROM notification n
  JOIN task t ON t.id = n.task_id
 WHERE NOT (t.assignee_person_id = n.person_id
            AND (t.status = 'triage'
                 OR (t.delegate_agent_id IS NOT NULL AND t.done_at IS NULL AND t.status <> 'dropped'
                     AND t.agent_state IN ('needs_input', 'plan_review', 'in_review'))))
 GROUP BY n.person_id, n.task_id
HAVING bool_and(n.read_at IS NOT NULL);

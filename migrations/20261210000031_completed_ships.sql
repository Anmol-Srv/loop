WITH moved AS (
  SELECT t.id,
         CASE WHEN p.department IS DISTINCT FROM 'design' THEN 'in_progress'
              WHEN t.done_at IS NULL THEN 'handoff'
              ELSE 'shipped' END AS finish,
         CASE WHEN p.department = 'design' THEN 'handoff' ELSE 'shipped' END AS target
    FROM task t
    LEFT JOIN person p ON p.id = t.assignee_person_id
   WHERE t.needs_change AND (t.status = 'completed' OR t.review_target = 'completed')
)
UPDATE task t
   SET status = CASE WHEN t.status = 'completed' THEN m.finish ELSE t.status END,
       done_at = CASE
         WHEN t.status = 'completed' AND m.finish = 'in_progress' THEN NULL
         WHEN t.status = 'completed' AND m.finish = 'shipped' THEN coalesce(t.done_at, t.updated_at)
         ELSE t.done_at END,
       review_target = CASE WHEN t.review_target = 'completed' THEN m.target ELSE t.review_target END
  FROM moved m
 WHERE m.id = t.id;

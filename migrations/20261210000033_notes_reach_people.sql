CREATE OR REPLACE FUNCTION notify_on_note() RETURNS trigger AS $$
DECLARE
  owner uuid;
  actor text;
  who uuid;
  words text;
BEGIN
  SELECT assignee_person_id INTO owner FROM task WHERE id = NEW.task_id;
  IF NEW.agent_id IS NOT NULL THEN
    actor := coalesce((SELECT name FROM agent WHERE id = NEW.agent_id), 'Your agent');
    IF NEW.kind = 'question' THEN
      PERFORM notify(owner, 'question', NEW.task_id, actor, NEW.body);
    ELSIF NEW.kind = 'submission' THEN
      PERFORM notify(owner, 'submitted', NEW.task_id, actor, NEW.body);
    END IF;
  ELSIF NEW.kind = 'note' THEN
    actor := coalesce((SELECT name FROM person WHERE id = NEW.author_id), 'Someone');
    words := ' ' || lower(regexp_replace(NEW.body, '[^[:alnum:]@._-]+', ' ', 'g')) || ' ';
    words := regexp_replace(words, '\.+ ', ' ', 'g');
    FOR who IN
      SELECT owner
      UNION SELECT created_by FROM task WHERE id = NEW.task_id
      UNION SELECT author_id FROM note WHERE task_id = NEW.task_id AND kind = 'note'
      UNION SELECT id FROM person
             WHERE strpos(words, ' @' || lower(split_part(name, ' ', 1)) || ' ') > 0
                OR strpos(words, ' @' || lower(split_part(email, '@', 1)) || ' ') > 0
    LOOP
      IF who IS DISTINCT FROM NEW.author_id
         AND EXISTS (SELECT 1 FROM person WHERE id = who AND deleted_at IS NULL) THEN
        PERFORM notify(who, 'note', NEW.task_id, actor, NEW.body);
      END IF;
    END LOOP;
  END IF;
  RETURN NEW;
END $$ LANGUAGE plpgsql;

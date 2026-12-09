CREATE TABLE autopilot (
  id                    boolean PRIMARY KEY DEFAULT true CHECK (id),
  accept_filings_at     real CHECK (accept_filings_at BETWEEN 0 AND 1),
  hand_off_by_default   boolean NOT NULL DEFAULT false,
  plan_review           text NOT NULL DEFAULT 'all' CHECK (plan_review IN ('all', 'risky', 'none')),
  question_wait_minutes integer CHECK (question_wait_minutes > 0),
  ship_on_merge         boolean NOT NULL DEFAULT false,
  move_statuses         boolean NOT NULL DEFAULT false,
  archive_after_days    integer CHECK (archive_after_days > 0),
  updated_at            timestamptz NOT NULL DEFAULT now()
);

INSERT INTO autopilot DEFAULT VALUES;

ALTER TABLE task
  ADD COLUMN default_answer text,
  ADD COLUMN blocked_from text;

ALTER TABLE task_plan
  ADD COLUMN risky boolean NOT NULL DEFAULT false,
  ADD COLUMN auto_approved boolean NOT NULL DEFAULT false;

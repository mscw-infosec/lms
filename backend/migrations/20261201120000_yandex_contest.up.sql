ALTER TYPE TASK_TYPE ADD VALUE IF NOT EXISTS 'yandex_contest';

-- Pool of internal Yandex Contest users pre-created by an administrator.
-- Passwords are stored in plaintext on purpose: they are shown to students.
CREATE TABLE IF NOT EXISTS yacontest_accounts
(
    login       TEXT PRIMARY KEY,
    password    TEXT        NOT NULL,
    user_id     UUID UNIQUE REFERENCES users (id) ON DELETE SET NULL,
    assigned_at TIMESTAMPTZ,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

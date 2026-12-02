DROP TABLE IF EXISTS yacontest_accounts;

DELETE FROM tasks WHERE task_type = 'yandex_contest';

ALTER TYPE TASK_TYPE RENAME TO TASK_TYPE_OLD;
CREATE TYPE TASK_TYPE AS ENUM ('single_choice', 'multiple_choice', 'short_text', 'long_text', 'ordering', 'file_upload', 'ctfd');
ALTER TABLE tasks ALTER COLUMN task_type TYPE TASK_TYPE USING task_type::TEXT::TASK_TYPE;
DROP TYPE TASK_TYPE_OLD;

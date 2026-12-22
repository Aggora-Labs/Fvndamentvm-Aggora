DROP INDEX idx_taken_from;
ALTER TABLE peers DROP COLUMN taken_from;
ALTER TABLE peers DROP COLUMN over_quota;
ALTER TABLE peers DROP COLUMN connected_from;

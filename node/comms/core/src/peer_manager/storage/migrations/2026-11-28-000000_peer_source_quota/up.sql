-- Story 20.2 (D-834): peer rows are bounded by the source they were taken from.
--
-- These columns are read and written with raw SQL only and are not part of the diesel `peers` table, so a row read by
-- the node, or by an older version of it, has the same columns as before.

-- Who supplied this row: the address range of the connection it arrived on, or the supplying peer where that
-- connection has no external address (see `peer_source_key`). NULL for a row the operator configured, a row this node
-- asked for by key, and every row stored before this migration.
ALTER TABLE peers ADD COLUMN taken_from TEXT;

-- 1 for a row beyond its source's quota. Such a row is stored (the peer is served and can be banned) but it is not a
-- dial candidate until this node has reached it, or a source with room supplies it again.
ALTER TABLE peers ADD COLUMN over_quota INTEGER NOT NULL DEFAULT 0;

-- The source key of the last connection to or from this peer. Rows the peer relays in a message are taken from it.
ALTER TABLE peers ADD COLUMN connected_from TEXT;

-- With `over_quota`, so that counting a source's rows within quota never walks the rows it is holding out: a source
-- that floods the table must not make each of its further rows dearer to store.
CREATE INDEX idx_taken_from ON peers (taken_from, over_quota);

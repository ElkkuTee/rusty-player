CREATE TABLE feedback (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  text TEXT NOT NULL,
  version TEXT NOT NULL,
  system TEXT NOT NULL
);

-- Who did what in the last hour, only for the limits. `who` is a scrambled internet address.
CREATE TABLE hits (
  id TEXT PRIMARY KEY,
  at INTEGER NOT NULL,
  kind TEXT NOT NULL,
  who TEXT NOT NULL
);
CREATE INDEX hits_by_kind ON hits (kind, at);

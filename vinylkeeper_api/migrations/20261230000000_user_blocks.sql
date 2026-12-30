-- A member blocks another: neither sees the public collections, additions or likes of the other.
-- The blocked member is not told. Both rows go with either account.
CREATE TABLE user_blocks (
    blocker_id integer NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    blocked_id integer NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at timestamp with time zone NOT NULL DEFAULT now(),
    PRIMARY KEY (blocker_id, blocked_id),
    CONSTRAINT user_blocks_not_self CHECK (blocker_id <> blocked_id)
);

-- The filters look the pair up both ways
CREATE INDEX ix_user_blocks_blocked_id ON user_blocks (blocked_id, blocker_id);

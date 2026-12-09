CREATE TABLE connection_config (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    session_url TEXT NOT NULL,
    api_token TEXT NOT NULL
);

-- Bind a JSON array of recorded events to ?1. No disk tables are used.
WITH physical AS (
    SELECT CAST(j.key AS integer) AS pos,
           substr(j.value, 1, 1) AS kind,
           CAST(substr(j.value, 2) AS integer) AS ms
    FROM json_each(?1) AS j
    WHERE substr(j.value, 1, 1) IN ('D', 'U')
), edges AS (
    SELECT *, lag(kind, 1, 'U') OVER (ORDER BY pos) AS prior_kind
    FROM physical
), presses AS (
    SELECT pos, ms, lag(ms) OVER (ORDER BY pos) AS previous
    FROM edges
    WHERE kind = 'D'
      AND prior_kind = 'U'
)
SELECT coalesce((
    SELECT ms FROM presses
    WHERE ms - previous BETWEEN 0 AND 600
    ORDER BY pos LIMIT 1
), -1);

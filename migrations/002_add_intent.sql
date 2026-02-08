-- Add intent field to entities.
-- Intent captures the designer's motivation — why this entity exists,
-- what problem it solves, design constraints. Context that can't be
-- gleaned from reading the source code alone.
ALTER TABLE entities ADD COLUMN intent TEXT;

-- Also track intent in entity snapshots (version history).
ALTER TABLE entity_snapshots ADD COLUMN intent TEXT;

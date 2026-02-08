-- Migration 003: Add author field to chains
-- Tracks who instigated the work (usually the human who asked the agent)
ALTER TABLE chains ADD COLUMN author TEXT;

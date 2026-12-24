-- Restore the table-owner bypass while keeping row-level security enabled.
ALTER TABLE agent.external_comms NO FORCE ROW LEVEL SECURITY;

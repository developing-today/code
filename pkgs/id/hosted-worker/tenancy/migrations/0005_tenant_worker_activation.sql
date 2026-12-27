-- #20353: a D1 database id alone does not make its WFP UserDO
-- authoritative. Front-door dispatch switches only after platform
-- migration records the verified target activation proof here.
ALTER TABLE tenant_db ADD COLUMN tenant_worker_activation TEXT;

UPDATE meta SET value = '5' WHERE name = 'schema_version';

ALTER TABLE correo_cuenta ADD COLUMN imap_host TEXT NOT NULL DEFAULT '';
ALTER TABLE correo_cuenta ADD COLUMN imap_port INTEGER NOT NULL DEFAULT 993;
ALTER TABLE correo_cuenta ADD COLUMN smtp_host TEXT NOT NULL DEFAULT '';
ALTER TABLE correo_cuenta ADD COLUMN smtp_port INTEGER NOT NULL DEFAULT 587;
ALTER TABLE correo_cuenta ADD COLUMN usuario TEXT NOT NULL DEFAULT '';
ALTER TABLE correo ADD COLUMN uid_externo TEXT;
CREATE UNIQUE INDEX idx_correo_cuenta_uid ON correo (cuenta_id, uid_externo) WHERE uid_externo IS NOT NULL;

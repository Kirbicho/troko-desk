CREATE TABLE conversacion (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  titulo TEXT NOT NULL,
  fecha_creacion TEXT NOT NULL DEFAULT (datetime('now')),
  fecha_actualizacion TEXT NOT NULL DEFAULT (datetime('now')),
  archivada INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE mensaje_chat (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  conversacion_id INTEGER NOT NULL REFERENCES conversacion(id) ON DELETE CASCADE,
  rol TEXT NOT NULL CHECK (rol IN ('USUARIO','TROKO','SISTEMA')),
  contenido TEXT NOT NULL,
  tipo_tarjeta TEXT NOT NULL DEFAULT 'TEXTO' CHECK (tipo_tarjeta IN ('TEXTO','HABITO','MODELO','TAREA')),
  metadatos_json TEXT,
  timestamp TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE tarea (
  id INTEGER PRIMARY KEY,
  titulo TEXT NOT NULL,
  descripcion TEXT NOT NULL DEFAULT '',
  prioridad TEXT NOT NULL DEFAULT 'media' CHECK (prioridad IN ('alta','media','baja')),
  etiqueta TEXT NOT NULL DEFAULT '',
  estado TEXT NOT NULL DEFAULT 'pendiente',
  fecha_vencimiento TEXT,
  completada INTEGER NOT NULL DEFAULT 0,
  creada_por_ia INTEGER NOT NULL DEFAULT 0,
  creada_en TEXT NOT NULL DEFAULT (datetime('now')),
  orden INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE habito (
  id INTEGER PRIMARY KEY,
  nombre TEXT NOT NULL,
  meta_diaria INTEGER NOT NULL DEFAULT 1,
  unidad TEXT NOT NULL DEFAULT '',
  intervalo_minutos INTEGER NOT NULL DEFAULT 0,
  hora_inicio TEXT,
  hora_fin TEXT,
  hora_recordatorio TEXT NOT NULL DEFAULT '',
  color TEXT NOT NULL DEFAULT 'lime',
  activo INTEGER NOT NULL DEFAULT 1,
  orden INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE registro_habito (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  habito_id INTEGER NOT NULL REFERENCES habito(id) ON DELETE CASCADE,
  fecha TEXT NOT NULL,
  cantidad_registrada INTEGER NOT NULL DEFAULT 1,
  hora_registro TEXT NOT NULL DEFAULT (datetime('now')),
  UNIQUE (habito_id, fecha)
);

CREATE TABLE sesion_enfoque (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  tarea_id INTEGER REFERENCES tarea(id) ON DELETE SET NULL,
  duracion_minutos INTEGER NOT NULL,
  estado TEXT NOT NULL DEFAULT 'COMPLETADA' CHECK (estado IN ('COMPLETADA','INTERRUMPIDA')),
  inicio TEXT,
  fin TEXT,
  fecha TEXT NOT NULL,
  tipo TEXT NOT NULL DEFAULT 'enfoque',
  etiqueta TEXT NOT NULL DEFAULT '',
  hora TEXT NOT NULL DEFAULT ''
);

CREATE TABLE modelo_ia (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  nombre_modelo TEXT NOT NULL,
  version TEXT NOT NULL DEFAULT '',
  ruta_archivo TEXT,
  hash_sha256 TEXT,
  tamano_bytes INTEGER,
  estado TEXT NOT NULL DEFAULT 'ACTIVO' CHECK (estado IN ('ACTIVO','PENDIENTE_REINICIO','ELIMINADO'))
);

CREATE TABLE configuracion (
  clave TEXT PRIMARY KEY,
  valor TEXT,
  cifrado INTEGER NOT NULL DEFAULT 0,
  fecha_modificacion TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE correo_cuenta (
  id INTEGER PRIMARY KEY,
  nombre TEXT NOT NULL,
  correo TEXT NOT NULL DEFAULT ''
);

CREATE TABLE correo (
  id INTEGER PRIMARY KEY,
  cuenta_id INTEGER NOT NULL REFERENCES correo_cuenta(id) ON DELETE CASCADE,
  carpeta TEXT NOT NULL DEFAULT 'recibidos',
  remitente TEXT NOT NULL DEFAULT '',
  correo TEXT NOT NULL DEFAULT '',
  color TEXT NOT NULL DEFAULT '',
  asunto TEXT NOT NULL DEFAULT '',
  cuerpo TEXT NOT NULL DEFAULT '',
  fecha TEXT NOT NULL DEFAULT '',
  leido INTEGER NOT NULL DEFAULT 0,
  favorito INTEGER NOT NULL DEFAULT 0,
  orden INTEGER NOT NULL DEFAULT 0
);

# Manual de Troko Desk v1.1.0

> **Versión de escritorio (Tauri):** este manual explica cómo usar la aplicación. Si lo que buscas es compilar el proyecto a .exe, lee primero **`README.md`** (requisitos, abrir en VS Code, `npm run tauri dev` y `npm run tauri build`). Una vez instalada la app, todo lo de abajo aplica igual: la ventana de Troko Desk es la aplicación.

## Qué es

Troko Desk es tu asistente de escritorio con IA local: chat, tareas, hábitos, enfoque (pomodoro), correo, Mi PC y ajustes, todo en un solo lugar y sin nube. Tus datos viven solo en tu equipo.

Al abrir la app por primera vez verás el **EULA** (licencia de uso); en versiones instaladas también puede pedirte una **clave de licencia**. En modo desarrollo no se exige licencia.

**Versión:** 1.1 · **Fecha:** 9 de diciembre de 2026

## Qué incluye el .zip

| Archivo | Para qué sirve |
|---|---|
| `troko-desk.html` | La aplicación completa (un solo archivo, se abre en el navegador) |
| `MANUAL.md` | Este manual |
| `README.md` | Inicio rápido |

## Cómo hacerlo funcional

### 1. Abrir la aplicación

1. Descomprime el archivo `Troko-Desk-v1.1.0.zip` en una carpeta (por ejemplo, en el Escritorio).
2. Haz **doble clic** en `troko-desk.html`.
3. Se abrirá en tu navegador (Chrome o Edge recomendados). No necesitas instalar nada ni tener internet: funciona 100% en local.

> **Recomendado:** usa Chrome o Microsoft Edge, porque son los que mejor soportan la entrada por voz y las notificaciones del sistema.

### 2. Primera vez

Al abrirlo verás el panel de **Inicio** con el resumen del día. El estado lateral dirá **"Sin modelo"** hasta que cargues un archivo de modelo en Ajustes (ver sección 6). **El chat funciona aunque no haya modelo cargado**, porque usa el motor local de Troko.

La aplicación trae datos de ejemplo (una tarea, el hábito "Agua" y tres correos de demostración) para que veas cómo funciona cada módulo. Puedes borrarlos o editarlos libremente.

---

## Cómo usar cada módulo

> En la barra lateral, **«Salir de Troko»** cierra la aplicación de forma segura: detiene el temporizador de enfoque, guarda su estado, libera el modelo de la memoria y cierra la base de datos.

### Inicio

Es el resumen del día: tareas pendientes de hoy, progreso de tus hábitos, minutos de enfoque acumulados, estado de tu PC y el estado del modelo de IA. Desde aquí puedes saltar a cualquier módulo con las tarjetas.

### Chat (el módulo que fallaba, ya corregido)

Escribe en el campo **"Escribe con Troko..."** o pulsa el micrófono **🎙️** para dictar por voz (Chrome/Edge, en español).

Troko entiende órdenes en lenguaje natural y **ejecuta la acción** mostrando una tarjeta de confirmación en el chat. Prueba con:

| Di o escribe | Lo que hace Troko |
|---|---|
| `Recuérdame tomar 8 vasos de agua al día cada hora y media` | Crea el hábito "Agua" (8 vasos, aviso cada 90 min) |
| `Crea una tarea para entregar el documento mañana` | Crea la tarea con fecha de mañana |
| `Crea una tarea urgente para hoy a las 5` | Crea la tarea con prioridad alta y hora |
| `¿Qué tareas tengo?` | Te lista las pendientes |
| `Completa la tarea del documento` | Marca esa tarea como completada |
| `Inicia una sesión de enfoque de 25 minutos` | Arranca el temporizador pomodoro |
| `¿Cómo está mi PC?` | Te da el diagnóstico rápido del equipo |
| `¿Tengo correos nuevos?` | Te lista los correos sin leer |
| `¿Qué hora es?` / `¿Qué día es?` | Te dice la hora o la fecha |
| `Ayuda` | Te muestra todo lo que puede hacer |

También puedes pulsar las **sugerencias** que aparecen sobre el campo de texto.

El historial del chat se guarda solo en tu equipo. Puedes limpiarlo con el botón **🗑️**.

Las acciones que Troko ejecuta (crear tarea o hábito, iniciar enfoque, completar tarea) se muestran como **tarjetas de confirmación** dentro del chat.

> **Nota honesta:** si hay un modelo GGUF cargado en Ajustes, el chat responde con inferencia real en tu equipo (Candle, en Rust), en streaming y recordando los últimos turnos de la conversación. Si no hay modelo cargado, usa un motor local por reglas que entiende órdenes en español y ejecuta acciones reales, pero no redacta textos largos ni razona como un LLM grande.

### Tareas

- **Nueva tarea:** título, descripción, prioridad (alta / media / baja), fecha y hora límite, etiquetas y estado (pendiente / en progreso / completada).
- **Filtros:** Todas, Pendientes, En progreso, Completadas, Prioridad alta, y búsqueda por texto.
- **Acciones:** marca completada con el ✓, cambia el estado con "Estado", edita o elimina.
- Las tareas que creas desde el chat aparecen aquí automáticamente.

### Hábitos

- **Nuevo hábito:** nombre, meta diaria (ej. 8), unidad (ej. vasos), intervalo de aviso (ej. 90 min) y horario activo (ej. 07:00 a 22:00).
- **Registrar avance:** pulsa **+1** (o +2) cada vez que cumplas. La barra muestra tu progreso del día.
- **Avisos:** dentro de tu horario activo, Troko te avisa cada intervalo con una notificación del sistema y un aviso dentro de la app, con botones para **registrar +1** o **posponer 15 min**.
- Para que suenen las notificaciones de hábitos: en la app de escritorio se emiten como notificaciones del sistema; en la versión de navegador debes aceptar el permiso. La app debe estar abierta (o minimizada) para que los avisos se disparen.

### Enfoque

- Temporizador tipo pomodoro: por defecto **25 min de enfoque** y **5 min de descanso** (cambiables en el módulo o en Ajustes).
- El temporizador corre en el backend de la app, así que sigue contando aunque minimices la ventana.
- Puedes **vincular una tarea** para enfocarte en ella.
- **Iniciar / Pausar / Reiniciar.** El anillo muestra el tiempo restante.
- Al terminar una sesión, queda registrada, suena un aviso y se propone el descanso.
- Durante la sesión, las notificaciones no críticas se silencian.
- **Estadísticas:** minutos enfocados hoy, sesiones de hoy y de siempre.

### Correo

- **Bandeja local** con carpetas Recibidos, Enviados y Borradores.
- Lee, marca favorito (⭐), elimina y busca correos.
- **Redactar:** crea un correo; con "Enviar (local)" queda en Enviados y con "Guardar borrador" queda en Borradores.
- **✨ Resumir con IA local:** genera un resumen corto del correo seleccionado.
- **Agregar cuenta:** pulsa **"Agregar cuenta"**, escribe nombre y dirección. Si es de Gmail, los servidores se rellenan solos (IMAP 993, SMTP 587). Escribe el usuario y la **contraseña de aplicación** y guarda. La contraseña se guarda en el llavero seguro del sistema, nunca en la base de datos.
- **Probar / Sincronizar:** con la cuenta activa, **Probar** verifica la conexión IMAP y **Sincronizar** trae los últimos correos de la bandeja de entrada a Recibidos.
- **Enviar de verdad:** si la cuenta tiene servidor SMTP configurado, «Enviar» manda el correo y lo guarda en Enviados.

> **Gmail:** activa la verificación en 2 pasos y crea una **contraseña de aplicación** (Cuenta de Google → Seguridad → Contraseñas de aplicaciones). No uses tu contraseña normal.

> **Nota honesta:** los tres correos de ejemplo siguen siendo locales; los mensajes reales aparecen cuando sincronizas tu cuenta. Sin cuenta configurada puedes redactar y guardar, pero los mensajes no salen a internet.

### Mi PC

Muestra las métricas reales que el navegador permite ver:

- **Núcleos de CPU**, **RAM aproximada**, **batería**, **red** y **plataforma**.
- **Memoria del proceso** (JS) y **almacenamiento del navegador**, con barras en vivo.
- **🧹 Limpiar caché temporal de Troko:** borra la caché temporal de la app y te confirma que se liberó.

> **Nota:** en la app de escritorio se leen CPU, RAM, discos, procesos y tiempo encendido reales con `sysinfo`. En la versión de navegador solo se muestra lo que el navegador expone (y la curva de CPU es una estimación).

### Ajustes

- **Modelo de IA local:** coloca tus archivos **.gguf** (y su **tokenizer.json**) en la carpeta de modelos (la ruta se muestra en Ajustes) y pulsa **Cargar**. Troko verifica el **SHA-256**, registra nombre, tamaño y ruta, ejecuta el modelo en tu equipo y el estado lateral cambia a **"● Listo"**. También puedes pegar la **URL** de un `.gguf` y pulsar **Descargar**: verás el progreso, se verifica el SHA-256 y, si ya había un modelo activo, aparece una tarjeta con **«Reiniciar ahora»** o **«Después»**. Al cargar uno nuevo se elimina el archivo del anterior para liberar espacio. Nada se sube a ningún lado.
- **Apariencia:** color de acento (lima, azul, ámbar o rosa).
- **Enfoque y avisos:** minutos de enfoque/descanso por defecto, notificaciones y sonido.
- **Isla dinámica:** mostrar u ocultar la isla dentro de la app.
- **Datos y respaldo:** ver cuánto ocupan tus datos, **exportar respaldo (JSON)** e **importar respaldo**, o **borrar todos los datos**.

---

## La isla dinámica

La isla es la **píldora flotante** de la parte superior de la pantalla. Te muestra:

- La **hora** en vivo.
- El **temporizador de enfoque** en curso (si hay uno).
- Contadores de **tareas pendientes** y **correos sin leer**.
- Accesos rápidos a los 8 módulos: **Inicio, Chat, Tareas, Hábitos, Enfoque, Correo, Mi PC y Ajustes**.

### Cómo usarla

| Acción | Cómo |
|---|---|
| Ir a un módulo | Pulsa su icono en la isla |
| Ver los nombres | Pulsa **⌄** para expandir la isla |
| Moverla | Arrástrala desde cualquier parte vacía |
| Ocultarla | Pulsa **✕** (se vuelve a mostrar en Ajustes → Isla dinámica) |
| **Sacarla de la ventana** | Pulsa **⤢** (se abre como ventana real separada) |

### La isla fuera de la ventana (lo que pediste)

Pulsa el botón **⤢** (o el botón **"⧉ Isla"** de la barra superior). La isla se abre en **su propia ventana real**, separada de Troko Desk.

- Esa ventana **sigue visible aunque minimices o cierres Troko Desk**: puedes dejarla en tu escritorio y pulsar cualquier módulo para volver a la app.
- Al pulsar un módulo en la isla separada, Troko Desk se trae al frente y abre ese módulo.
- La isla separada muestra en vivo la hora, el enfoque en curso, las tareas pendientes y los correos sin leer.
- Para cerrarla, pulsa su botón **✕**. La isla dentro de la app seguirá ahí.

> Si el navegador bloquea la ventana, permite las **ventanas emergentes** para este sitio y pulsa ⤢ de nuevo.

> **En la versión de escritorio (Tauri):** la isla es una **ventana nativa** del sistema, sin marco y siempre visible por encima de otros programas. Al cerrar la ventana principal de Troko Desk, la app no se cierra: se esconde y la isla queda en tu escritorio. Al pulsar un módulo en la isla, la ventana principal vuelve. Para salir de la app por completo, pulsa el botón **✕** de la isla.

### La isla como dock externo
- Al **cerrar o minimizar** la ventana principal, la cinta flotante aparece sobre el escritorio; al **restaurar** la app, se oculta sola.
- **Arrástrala** y se **acopla al borde más cercano** (arriba, abajo izquierda o derecha). En los bordes laterales se coloca en vertical.
- Cada icono abre un **panel compacto** con el módulo en versión reducida (chat, tareas, hábitos, enfoque, correo, Mi PC, ajustes). Vuelve a pulsar el mismo icono (o haz clic fuera) para cerrarlo.
- El botón de **casa** restaura la ventana principal de Troko Desk.

---

## Respaldo de tus datos

> **Dónde se guardan:** en la app de escritorio los datos viven en una base **SQLite** local (`troko.db`) dentro de la carpeta de datos de la aplicación; si abres el HTML en un navegador, se guardan en el almacenamiento local de ese navegador.

- **Exportar:** Ajustes → Exportar respaldo (JSON). Se descarga un archivo con todas tus tareas, hábitos, chat, correo y ajustes.
- **Importar:** Ajustes → Importar respaldo, elige el archivo JSON. Tus datos quedan restaurados.
- **Borrar todo:** Ajustes → Borrar todos los datos (pide confirmación).
- **Descargar el paquete:** en Ajustes también puedes descargar el `.zip` completo (app + manual). Necesita internet la primera vez para cargar la librería que arma el zip.

---

## Cómo hacer que se sienta como una app de escritorio

Opción rápida (Chrome/Edge):

1. Abre `troko-desk.html` en Chrome o Edge.
2. En el menú **⋮** → **"Instalar Troko Desk"** o **"Crear acceso directo"** (según el navegador, puede aparecer como "Guardar como aplicación").
3. Quedará como una app en tu escritorio / menú inicio, con su propia ventana.

Opción simple: crea un **acceso directo** a `troko-desk.html` en el Escritorio y ábrelo con doble clic.

La versión completa de escritorio (binario Tauri/Rust con el modelo GGUF corriendo de verdad) es un proyecto aparte: requiere compilar en tu laptop con Rust y descargar el modelo. Esta versión web cubre toda la funcionalidad de la app con el motor local por reglas.

---

## Limitaciones (para que no te lleves sorpresas)

1. **El chat depende del modelo cargado.** Con un GGUF cargado hay inferencia real local; sin modelo, usa un motor por reglas que entiende órdenes en español y ejecuta acciones, pero no redacta textos largos ni razona como un modelo grande.
2. **El correo es una bandeja local de demostración.** No conecta con tu cuenta real; para eso hace falta IMAP/SMTP en la versión de escritorio.
3. **Mi PC muestra métricas del navegador**, no el porcentaje real de CPU/RAM del sistema (el navegador no lo permite).
4. **La voz** depende del reconocimiento de voz de tu navegador (Chrome/Edge). Si no está disponible, escribe tu mensaje.
5. **Las notificaciones de hábitos** necesitan el permiso del navegador y que la app esté abierta (aunque sea minimizada).
6. **Dónde viven los datos:** en la app de escritorio, en una base SQLite local del equipo; si abres el HTML en un navegador, en el almacenamiento local de ese navegador. En ambos casos, haz respaldo en Ajustes de vez en cuando.
7. **Avisos de hábitos:** el planificador corre mientras la app está abierta (aunque esté minimizada). Si la cierras por completo, no hay avisos hasta que la vuelvas a abrir.

---

## Solución de problemas

| Problema | Solución |
|---|---|
| La app se ve en blanco o no carga | Ábrela con Chrome o Edge. Si la abriste desde el .zip sin descomprimir, descomprime primero la carpeta. |
| Mis tareas/hábitos desaparecieron | Revisa que sea la misma instalación/equipo (en escritorio los datos viven en la base SQLite de la app; en navegador, en el almacenamiento de ese navegador). Si tienes un respaldo JSON, impórtalo en Ajustes. |
| No suenan los avisos de hábitos | Acepta el permiso de notificaciones (Ajustes → Permiso de notificaciones) y deja la app abierta o minimizada. Revisa que el hábito esté activo y dentro de su horario. |
| La isla separada no se abre | Permite las ventanas emergentes para este sitio y pulsa ⤢ de nuevo. |
| El micrófono no funciona | Usa Chrome o Edge y acepta el permiso de micrófono. Si tu navegador no lo soporta, escribe el mensaje. |
| El chat no entiende mi orden | Dilo de forma parecida a los ejemplos de la sección Chat (por ejemplo, "Crea una tarea para mañana" o "Recuérdame tomar 8 vasos de agua al día cada hora y media"). |
| Quiero empezar de cero | Ajustes → Borrar todos los datos. |

---

*Troko Desk v1.1.0 — Hecho para funcionar en local, sin nube.*

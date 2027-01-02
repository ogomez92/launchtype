# Launchtype

*[Read in English](README.md)*

Escribí esta aplicación para lanzar rápidamente comandos (aplicaciones) con o sin argumentos de línea de comandos.

Tengo una aplicación para Mac llamada [Launchbar](https://www.obdev.at/products/launchbar/index.html) que hace esto de forma muy eficiente, permitiéndome ejecutar aplicaciones o páginas web mediante pequeños comandos o abreviaturas.

No me gusta tener el escritorio de Windows desordenado y a veces tengo muchas páginas web distintas con URLs complicadas que acabo guardando en archivos de texto; tenía que buscar el archivo, copiar la dirección al navegador, etc. Con esto se acabó.

Es un lanzador al que se accede pulsando Ctrl+Alt+Espacio, o Ctrl+Cmd+Espacio en Mac (puede que en el futuro lo haga configurable).

Puedes añadir comandos desde la interfaz. Por ejemplo, añadir chrome.exe con una URL como argumento para abrir una web, o añadir tu juego favorito poniendo la ruta del ejecutable para lanzarlo con un comando.

Desde la interfaz también puedes copiar comandos existentes, editarlos y eliminarlos.

Los comandos se guardan en un fichero commands.json (o el que indiques por línea de comandos) que puede editarse con cualquier editor de texto que soporte JSON.

> Antes esto era una aplicación en Python. Ahora está escrita en Rust (interfaz wxWidgets a través de [wxDragon](https://crates.io/crates/wxdragon)), lo que significa un único ejecutable nativo: sin intérprete, sin entorno virtual y sin instalar dependencias en la máquina donde lo ejecutas. Funciona en Windows y en macOS.

## Instalación

Coge la carpeta que produce una compilación (ver más abajo) y déjala donde quieras — Launchtype es portable. En Windows esa carpeta contiene `launchtype.exe`, `prism.dll`, `sounds/` y `locale/`. En macOS es `Launchtype.app`.

Todos tus archivos de datos viven **junto al ejecutable** (junto al paquete `.app` en macOS), así que todo el conjunto puede ir en un pendrive o en tu Dropbox:

`commands.json`, `settings.json`, `timers.json`, `alarms.json`, `clipboard_history.json`, `realtime_history.json`, `snippets/`, `screenshots/`.

No se escribe nada en el registro, en `AppData` ni en `~/Library`.

## Compilar desde el código fuente

Necesitas:

1. **Rust estable** (1.92 o posterior). Instálalo con [rustup](https://rustup.rs); la versión fijada está en `rust-toolchain.toml`.
2. **Un compilador de C++** para wxWidgets: en Windows, las Visual Studio Build Tools con la carga de trabajo "Desarrollo para el escritorio con C++"; en macOS, las herramientas de línea de comandos de Xcode (`xcode-select --install`).
El SDK de voz Prism, que se usa para hablar por el lector de pantalla, no necesita ninguna preparación: las porciones de Windows y macOS con las que se enlaza están incluidas en `vendor/prism-sdk/` (~6 MB) y `crates/prism-sys/build.rs` las usa por defecto. Apunta `PRISM_SDK_DIR` a un `prism-sdk-vX.Y.Z` completo solo si quieres compilar contra otra versión o para Linux.

Después:

```bash
cargo build --release -p launchtype
```

El ejecutable queda en `target/release/launchtype` (`.exe` en Windows). Durante el desarrollo también funciona `cargo run -p launchtype` — en Windows el script de compilación copia las DLL de Prism junto al binario para que arranque sin más.

Las pruebas se ejecutan con `cargo test`.

### Windows: compilar, desplegar y relanzar

```powershell
pwsh ./scripts/deploy.ps1
```

Compila en modo release, monta `dist/` (ejecutable + DLL de Prism + `sounds/` + `locale/`), cierra la instancia en ejecución, lo copia todo a `%USERPROFILE%\stuff\software\launchtype` y lo vuelve a lanzar. Tus archivos de datos de la carpeta de destino no se tocan nunca.

### macOS: generar el paquete .app

```bash
./scripts/bundle-mac.sh
```

Produce `dist/Launchtype.app`, firmado ad-hoc y con `LSUIElement` activado para que viva en segundo plano y se invoque con el atajo global en lugar de aparecer en el Dock. La primera captura de pantalla pedirá el permiso de Grabación de Pantalla.

El paquete se compila solo para la arquitectura de la máquina. `libprism.a` es universal, así que se puede generar una app universal compilando `aarch64-apple-darwin` y `x86_64-apple-darwin` y uniendo los dos binarios con `lipo`; el script no lo hace todavía.

### Organización del código

| Crate | Qué contiene |
|-------|--------------|
| `crates/launchtype-core` | Modelo de datos, almacenamiento, búsqueda, ajustes, i18n, fuentes de datos en tiempo real — sin interfaz, con pruebas unitarias |
| `crates/launchtype-services` | Efectos: ejecutar comandos, sonidos, portapapeles, capturas, escaneo de Steam y de las aplicaciones instaladas, visión por IA, planificadores |
| `crates/launchtype-app` | La interfaz wxDragon, los diálogos, el atajo global y la voz |
| `crates/prism`, `crates/prism-sys` | Envoltorio seguro y bindings del SDK de voz Prism |

Las traducciones son catálogos gettext en `assets/locale/<idioma>/LC_MESSAGES/`. `scripts/compile_catalog.py` compila un `.po` en un `.mo`, y `scripts/check_msgids.py` comprueba que toda cadena traducible del código tenga su entrada. `scripts/check_mnemonics.py` comprueba que ninguna ventana use dos veces la misma tecla Alt, en ninguno de los dos idiomas.

## Uso

La aplicación admite varios parámetros de línea de comandos:

- `-m, --start-minimized`: Arranca la aplicación minimizada
- `-s, --snippets-on-invoke`: Arranca en modo sustituciones en lugar de modo comandos
- `-q, --quiet`: Desactiva todos los sonidos en esta ejecución
- `-c, --commands [archivo]`: Indica un archivo de comandos personalizado (por defecto: commands.json)
- `-l, --steam-library [ruta]`: Indica una ruta personalizada de la biblioteca de Steam (por defecto: C:\Program Files (x86)\Steam\steamapps)

Una vez añadido un comando desde el botón Añadir de la interfaz, para usarlo puedes:

1. Seleccionarlo de la lista.
2. Escribir su acceso abreviado (si lo tiene) en la caja de texto.
3. Escribir suficientes letras del nombre para que aparezca en la lista y el lector de pantalla lo anuncie.

En modo comandos hay un cuadro combinado "Ordenar comandos por" que permite ordenar la lista por última modificación (lo predeterminado) o por número de usos. La elección se recuerda.

## Rutas portables (variables)

Launchtype está pensado para viajar: copia la carpeta a otro equipo (o a un Mac) y sigue funcionando. Normalmente hay dos cosas que lo impiden, y ambas se resuelven con variables que puedes poner en la ruta o en los argumentos de un comando.

Una variable se escribe `{{nombre}}` y cada equipo la resuelve por su cuenta. Las llaves dobles son intencionadas: `%nombre%` sería ambiguo con las URL codificadas en porcentaje (`?sex%5B%5D=female`), habituales en los argumentos de comandos reales.

### Variables de carpetas

| Variable | Windows | macOS |
| --- | --- | --- |
| `{{home}}` | `C:\Users\tu_usuario` | `/Users/tu_usuario` |
| `{{desktop}}`, `{{documents}}`, `{{downloads}}` | tus carpetas Escritorio / Documentos / Descargas | las mismas carpetas |
| `{{music}}`, `{{pictures}}`, `{{videos}}` | tus carpetas Música / Imágenes / Vídeos | las mismas carpetas |
| `{{onedrive}}` | tu carpeta OneDrive | tu carpeta OneDrive |
| `{{appdata}}` | `%APPDATA%` (itinerante) | `~/Library/Application Support` |
| `{{localappdata}}` | `%LOCALAPPDATA%` | `~/Library/Application Support` |
| `{{programfiles}}` | `C:\Program Files` | `/Applications` |
| `{{programfiles86}}` | `C:\Program Files (x86)` | `/Applications` |
| `{{programdata}}` | `C:\ProgramData` | `/Library/Application Support` |
| `{{temp}}` | la carpeta temporal | la carpeta temporal |
| `{{launchtype}}` | la carpeta desde la que se ejecuta Launchtype | la misma |
| `{{username}}` | tu nombre de usuario por sí solo, para argumentos | el mismo |

Las barras invertidas de Windows se traducen automáticamente, así que `{{home}}\stuff\notas.txt` escrito en Windows abre `/Users/tu_usuario/stuff/notas.txt` en un Mac.

### Variables de navegadores

`{{browser}}` es lo que use tu sistema operativo para abrir un enlace, así que un comando con `{{browser}}` como ruta y una URL como argumento funciona en cualquier sitio.

`{{chrome}}`, `{{firefox}}`, `{{edge}}`, `{{brave}}`, `{{vivaldi}}`, `{{opera}}` y `{{safari}}` nombran un navegador concreto, para que puedas mantener unos enlaces en un navegador y otros en otro. Cada uno se busca en las ubicaciones de instalación habituales de la plataforma actual y **recurre a `{{browser}}` cuando ese navegador no está instalado**: un comando con `{{chrome}}` sigue abriéndose en un Mac que solo tenga Safari, en lugar de fallar.

### La variable de consulta

`{{query}}` es la única variable que ningún equipo puede resolver: Launchtype te la pide *a ti*, cada vez que se ejecuta el comando. Convierte un comando en una plantilla, de modo que un solo comando guardado cubre todo lo que quieras buscar, en lugar de un comando por búsqueda.

```
Ruta:       {{browser}}
Argumentos: https://www.google.com/search?q={{query}}
Nombre:     google
```

Al ejecutarlo la ventana se queda abierta: el campo de entrada pasa a pedirte las palabras de la búsqueda en vez de buscar entre tus comandos, y tu lector de pantalla dice "Parámetro de consulta 1" acompañado de su propio sonido. Escribe lo que buscas, pulsa Intro y el navegador abre los resultados. Mientras escribes no se filtra nada (el texto es la respuesta, no una búsqueda), así que una consulta puede empezar por `?`, `@` o cualquier otro carácter de modo sin cambiar de modo, y suena un sonido de escritura distinto en cada pulsación para que oigas cuál de las dos cosas está haciendo el campo.

Un comando puede llevar tantas como quiera, tanto en la ruta como en los argumentos. Se piden en el orden en que aparecen, primero la ruta, anunciadas como "Parámetro de consulta 1", "Parámetro de consulta 2", etc., y el comando se lanza en cuanto entra la última. Escape se sale sin ejecutar nada.

Las respuestas que caen dentro de una URL se codifican en porcentaje, así que sobreviven los espacios, los acentos, los ampersands y las comas: buscar `gatos, perros` abre una única búsqueda de `gatos, perros` en lugar de dos argumentos. En cualquier otro sitio la respuesta pasa tal cual se escribió, porque un `{{query}}` que hace de nombre de archivo tiene que seguir siendo un nombre de archivo:

```
Ruta:       {{home}}\bin\rg.exe
Argumentos: -i, {{query}}, {{documents}}
Nombre:     buscar en mis documentos
```

Wikipedia funciona igual, con la respuesta en la ruta de la URL en vez de en la cadena de consulta: `https://es.wikipedia.org/wiki/{{query}}`.

### La fecha y la hora

Cuatro variables las responde el reloj en lugar del equipo:

- `{{fecha}}` — hoy, día/mes/año (`25/08/2026`)
- `{{date}}` — hoy, mes/día/año (`08/25/2026`)
- `{{hora}}` — la hora actual, formato de 24 horas (`15:07`)
- `{{time}}` — la hora actual, formato de 12 horas (`3:07 PM`)

El nombre elige el formato, no el idioma en el que esté funcionando Launchtype. Una sustitución se escribe en el idioma en el que se va a *leer*, así que si escribes a un cliente de Estados Unidos querrás `{{date}}` en esa línea y `{{fecha}}` en el resto.

Nunca se preguntan. Si lo que quieres es que *te pregunte* una fecha —el día en que se solicitó un informe, por ejemplo— ponle otro nombre: `{{fecha de solicitud}}` es una pregunta, `{{fecha}}` es hoy.

### Tus propias variables

`{{hola}}`, `{{firma}}`, `{{aviso legal}}`: un nombre y el texto que escribes una y otra vez. Lo escribes una vez, lo usas en tantas sustituciones y comandos como quieras, y el día que cambie lo cambias en un solo sitio.

Se guardan en `snippets/placeholders.json`, un objeto JSON normal que puedes abrir y editar a mano:

```json
{
  "hola": "Hola, ¿qué tal?",
  "firma": "Un saludo,\nOscar"
}
```

Una variable puede estar escrita a partir de las demás, incluidas las del reloj y las preguntas:

```json
{
  "encabezado": "Madrid, {{fecha}}",
  "cierre": "{{encabezado}}\n{{firma}}"
}
```

Un nombre que acaba llegando a sí mismo —directamente o dando la vuelta por otros dos— se detiene ahí y se queda en pantalla como `{{nombre}}`, en lugar de dar vueltas.

Las de Launchtype mandan. Una variable tuya llamada `home`, `query` o `fecha` se rechaza al escribirla, porque esos nombres ya significan algo en todas partes.

Tienen un modo propio, `_` (guion bajo). Lista todo lo que hay en el archivo, y puedes buscar tanto por el nombre como por lo que dice; los botones de siempre hacen lo de siempre: **Añadir** escribe una nueva, **Editar** cambia la que tengas seleccionada y **Eliminar** la borra. Intro también edita: aquí no hay nada que lanzar, y una variable se usa *nombrándola* desde una sustitución o un comando, no desde esta lista.

### Cómo añadirlas

En los diálogos Añadir y Editar comando, los botones "Variable de ruta..." y "Variable de argumento..." abren un menú con todas las variables, su descripción y a qué se resuelven en este equipo. `{{query}}` encabeza el menú (es la única que no tiene nada que resolver) y tus propias variables van después de las de Launchtype, cada una con el texto al que equivale. Al elegir una se inserta donde está el cursor y el foco se queda en el campo, para que puedas seguir escribiendo.

El diálogo de sustituciones tiene el mismo menú en "Insertar variable...", con el reloj y las tuyas: una firma con `{{programfiles}}` dentro no se le ocurre a nadie, aunque sigue funcionando si la escribes. Y el diálogo Añadir/Editar variable también, que es la forma de escribir una variable a partir de las demás.

El botón Examinar también lo hace por ti: si eliges un archivo dentro de tu carpeta de usuario, se guarda como `{{home}}\...` en lugar de dejar tu nombre de usuario fijado.

### La comprobación al iniciar

Cuando Launchtype encuentra rutas que solo funcionan en este equipo, ofrece reemplazarlas. Lo comprueba la primera vez que se usa cada archivo de comandos desde que se inicia Launchtype, ya sea al arrancar o al cambiar a él. La lista se agrupa por regla y no por comando (una sola línea que dice `C:\Program Files\Google\Chrome\Application\chrome.exe pasa a ser {{chrome}} (189 en uso)` en vez de 189 filas distintas) y todo viene marcado por omisión. "Corregir seleccionados" las reescribe, "Ahora no" vuelve a preguntar la próxima vez que se ejecute Launchtype y "No preguntar nunca más" desactiva la comprobación (puedes reactivarla en Ajustes).

El mismo diálogo lista también las rutas que ninguna variable puede rescatar: una letra de unidad o un recurso de red que solo existe en el equipo donde se añadió el comando. Se muestran solo a título informativo; esos comandos hay que editarlos o borrarlos a mano. Nunca abren el diálogo por sí solas, así que unas cuantas unidades muertas no te darán la lata en cada arranque.

## Modo rutas

Pulsa `/` (barra) en el campo de entrada y Launchtype mira lo que has copiado. Archivos copiados en el Explorador o en el Finder, una ruta de "Copiar como ruta de acceso", varias rutas pegadas desde una terminal, una URL `file://` del navegador: todo llega igual. La lista de resultados pasa entonces a ser lo que se puede hacer con esos archivos, y cada fila dice sobre cuáles lo hará, así que lo que oyes antes de pulsar intro es exactamente lo que va a pasar: "Convertir recording.wav a FLAC", "Resumir 3 archivos con Claude", "Abrir una terminal en música".

Al entrar en el modo se anuncia lo que ha encontrado: el nombre si hay un archivo, cuántos si hay varios, y "no hay nada en el portapapeles" si no hay nada. Si copias algo nuevo, elige "Volver a leer el portapapeles" en lugar de salir y volver a entrar.

Solo se listan las filas que tienen sentido. Un portapapeles lleno de MP3 no ofrece "convertir a MP3"; un archivo de texto no ofrece ninguna conversión; y solo un vídeo ofrece "extraer la pista de audio". Las carpetas son la excepción: nadie mira dentro de una hasta que pulsas intro, así que se ofrecen todas las conversiones.

### Convertir audio

El trabajo lo hace `ffmpeg`, así que tiene que estar instalado: en el `PATH`, en alguna de las carpetas de instalación habituales, o indicado en los ajustes. Los formatos de destino son MP3, FLAC, WAV, M4A y OGG, y un vídeo se convierte igual de bien que un archivo de sonido: apúntalo a un MKV y pide MP3 y obtienes la banda sonora.

**Cada conversión se comprueba antes de darla por buena.** `ffprobe` lee el archivo resultante, y solo cuenta como convertido si de verdad tiene audio y dura aproximadamente lo mismo que el original. ffmpeg termina correctamente con muchos archivos que solo ha escrito a medias, y esta es la diferencia entre darse cuenta y no darse cuenta.

Cuando una conversión pasa esa comprobación se borra el original, que es el sentido del modo: lo has convertido porque querías el otro formato. Desmarca "Borrar el archivo original tras una conversión verificada" en los ajustes para quedarte con los dos. Una conversión que no pasa la comprobación borra *el resultado* y deja tu archivo exactamente donde estaba; se te dice qué archivo y por qué.

Nunca se sobrescribe nada. Si `song.flac` ya existe, obtienes `song (2).flac`.

**Una carpeta convierte todo lo que hay dentro.** Copia una carpeta — o varias, o una carpeta junto con algunos archivos — y las filas de conversión se ocupan de ella: "Convertir todo lo que hay en música a MP3", "Convertir song.wav y todo lo que hay en música a MP3". Las subcarpetas entran también, así que una discoteca entera o una temporada de episodios se hace de una sola pulsación.

Nadie mira dentro de la carpeta hasta que pulsas intro. Es a propósito: construir la lista no toca el disco nunca, que es lo que evita que una carpeta en un recurso de red dormido deje el modo colgado, así que la fila no puede decir cuántos archivos convertirá y promete la carpeta en su lugar. Al pulsar intro, todo archivo cuyo *nombre* diga que es audio o vídeo se le pasa a ffmpeg sin comprobar nada antes: un nombre que miente sobre su contenido falla como cualquier otro, con una línea en el informe, y el resto del lote sigue adelante. Los archivos que ya están en el formato que has pedido se saltan, así que "convertir todo lo que hay en música a MP3" sobre una carpeta de MP3 no convierte nada en lugar de reescribirlos todos.

Todo lo demás de una conversión sigue igual, **el borrado incluido**: cada archivo se verifica con ffprobe y luego se borra su original, que en una carpeta significa los originales de toda ella. Desmarca antes "Borrar el archivo original tras una conversión verificada" en los ajustes si no es lo que quieres. Cada resultado aterriza junto a su propio origen, en la subcarpeta de la que salió, y el modo pasa después a listar todo lo que ha escrito.

Una carpeta que no se puede leer, o que no tiene nada que convertir, lo dice por su nombre. Las conversiones son las filas en las que participa una carpeta: transcribir, la información multimedia y las filas de Claude siguen siendo para los archivos que hayas copiado tú.

**"Extraer la pista de audio"** es otra cosa distinta de convertir, y solo aparece con un vídeo que hayas copiado tú, nunca con una carpeta: el audio se copia fuera del contenedor sin recodificarlo, así que no se pierde nada y una película de dos horas tarda un segundo. Aterriza en el contenedor que le corresponde a ese códec — AAC en `.m4a`, Vorbis en `.ogg` — y el vídeo se queda como estaba. Un códec que no tiene contenedor propio lo dice en lugar de recodificar por su cuenta.

### Transcribir

**Claude no puede escuchar audio.** La API acepta texto, imágenes y PDF y nada más, así que la transcripción la hace en tu propio equipo Whisper, que se instala aparte: el `whisper-cli` de whisper.cpp, el comando `whisper` de OpenAI, `whisper-ctranslate2` o cualquiera equivalente. Launchtype lo busca en el `PATH`, o lo indicas en los ajustes junto con el modelo a usar: un nombre como `base` o `small` para los comandos estilo OpenAI, la ruta de un archivo `ggml-*.bin` para whisper.cpp.

Sea cual sea la grabación, ffmpeg la descodifica primero, así que se puede transcribir cualquier formato que ffmpeg lea. La transcripción va al portapapeles *y* se guarda como un `.txt` junto a la grabación, de modo que una transcripción larga no haya que repetirla nunca; y el modo pasa entonces a listar esa transcripción, lista para resumirla o corregirla.

### Preguntar a Claude

Esto usa la suscripción de Claude Code con la que ya has iniciado sesión, la misma que usan las descripciones de capturas, con el modelo que hayas elegido en los ajustes. Funciona con archivos de texto y PDF; si lo apuntas a una grabación, primero se transcribe y lo que lee Claude es la transcripción.

- **Resumir**: qué son los archivos y qué contienen, leído en voz alta y copiado.
- **Preguntar a Claude sobre...**: escribes una pregunta y Claude la responde a partir de los archivos. Se lee en voz alta y se copia.
- **Corregir**: ortografía, gramática y puntuación, con el texto corregido copiado y listo para pegar. Solo archivos de texto: te devuelve lo que escribiste, corregido.
- **Traducir...**: escribes un idioma y se copia la traducción conservando la disposición del original.

Nunca se recorta nada en silencio. Si hay demasiado texto para enviarlo de una vez, o el PDF es demasiado grande, se dice exactamente eso: un resumen de la primera quinta parte de un documento, presentado como el resumen del documento, sería peor que no tener resumen.

### Lo demás

- **Información multimedia** lee cuánto dura un archivo, su códec, frecuencia de muestreo, canales, tasa de bits, tamaño y el tamaño del vídeo si lo tiene, y copia esa misma línea para que puedas pegarla.
- **Información de texto** es lo mismo para un archivo de texto: líneas, palabras, caracteres y kilobytes.
- **Copiar el contenido** pone un archivo de texto en el portapapeles; si son varios, se unen bajo sus nombres.
- **Abrir en Visual Studio Code** abre todo en una sola ventana.
- **Abrir una terminal** abre una carpeta: si es un archivo, la carpeta donde está, y la fila dice de qué carpeta se trata. Las repetidas se agrupan, así que cinco archivos de la misma carpeta abren una sola terminal.

Las conversiones y las transcripciones se hacen en segundo plano y la ventana sigue siendo utilizable mientras tanto; un segundo intro mientras hay algo en marcha se rechaza en lugar de empezar el mismo trabajo dos veces.

## Ajustes

El botón Ajustes de la interfaz abre un diálogo donde puedes guardar estas preferencias en `settings.json`:

- Habilitar sonidos
- Arrancar minimizado
- Arrancar en modo sustituciones al invocar
- Buscar rutas específicas de este equipo en los archivos de comandos (ver [Rutas portables](#rutas-portables-variables))
- Ruta de la biblioteca de Steam
- Clave de la API web de Steam y cuenta de Steam, para los [juegos de Steam no instalados](#juegos-de-steam-no-instalados)
- Modelo de IA para las descripciones de capturas (Claude Opus, Sonnet o Haiku)
- Idioma de la interfaz (el mismo del sistema, inglés o español); se aplica al reiniciar la aplicación
- Formato de fecha: el orden en que se leen las fechas escritas, siempre con el año primero: año, mes, día (EE. UU., `20251001`) o año, día, mes (europeo, `20150110`). Lo usa el [modo Google Calendar](#google-calendar)
- Archivo de comandos: una lista desplegable con todos los `.json` con forma de comandos que hay junto a la aplicación, para mantener conjuntos separados (trabajo, casa, un juego) y cambiar entre ellos sin reiniciar. También puedes escribir un nombre nuevo para empezar uno desde cero. Con el [modo `>`](#cambiar-de-archivo-de-comandos) se cambia más rápido.
- Servidor, puerto, usuario, archivo de clave privada y contraseña de SSH, que usa el modo SSH
- Minutos sin usar tras los que se bloquea la caja fuerte, y segundos que un secreto copiado puede quedarse en el portapapeles (ver [Caja fuerte cifrada](#caja-fuerte-cifrada))
- Programa o carpeta de ffmpeg, si una conversión verificada borra el original, y el transcriptor Whisper y su modelo, todo ello para el [modo rutas](#modo-rutas). Deja vacías las dos casillas de programa para que se busquen en el `PATH`.

Los parámetros de línea de comandos tienen prioridad sobre estos ajustes durante la ejecución actual (por ejemplo, pasando `-q` se desactivan los sonidos aunque el ajuste esté habilitado, y pasando `-m` se arranca minimizado aunque el ajuste esté desactivado).

Cada campo tiene su propia tecla Alt. OK, Cancelar y los botones Examinar no tienen: Intro guarda, Escape cancela y cada botón Examinar va justo después de su campo.

## Cambiar de archivo de comandos

Escribe `>` (mayor que) para cambiar entre los archivos de comandos que hay junto a la aplicación, por ejemplo uno de casa y otro del trabajo. Launchtype dice cuál está en uso y a cuál cambiará Intro. El que está en uso es el último de la lista, así que con dos archivos `>` y luego Intro siempre pasa de uno a otro. Si hay más, baja con las flechas hasta el que quieras o escribe parte de su nombre.

Después de cambiar vuelves al modo comandos con el archivo nuevo, listo para ejecutar algo. La elección se recuerda para el próximo arranque, salvo que esta ejecución se haya iniciado con `-c`.

## Importar otro archivo de comandos

El botón "Importar..." trae comandos desde un segundo `commands.json`: el de tu otro equipo, un conjunto que te ha pasado alguien, o el archivo del trabajo que tienes junto al de casa. Búscalo y, si de verdad es un archivo de comandos, un diálogo lista lo que contiene.

**Solo se listan los comandos que aún no tienes.** Un comando cuenta como ya presente cuando comparte el id con uno de los tuyos, o cuando apunta a la misma ruta con los mismos argumentos y el mismo nombre para mostrar (las mayúsculas y `\` frente a `/` no cuentan como diferencia). El diálogo dice cuántos se han dejado fuera por ese motivo.

Importar solo añade, y en eso consiste todo el diseño:

- nada de lo que ya está en tu lista se edita, se reapunta, se renombra ni se elimina;
- nunca se te pregunta si quieres reemplazar un comando que ya tienes: esos ni siquiera aparecen en la lista;
- lo peor que puede hacer una importación descuidada es añadir filas, que luego puedes eliminar.

Todo aparece marcado de entrada; "Seleccionar todo" y "Seleccionar ninguno" están ahí para cuando solo quieres unos pocos de un archivo largo. Cada fila se lee como el nombre del comando, su ruta y lo que hayan detectado las comprobaciones:

- **su atajo ya está ocupado**, por uno de tus comandos o por un comando anterior del mismo archivo. Solo se ejecuta el primer comando que coincide con un atajo, así que la copia importada entra sin él en lugar de llegar muerta; ponle un atajo nuevo desde el diálogo de edición.
- **una variable sin resolver**: un `{{error}}`, o una variable de una versión más reciente, en la ruta o en los argumentos. Se lanzaría literalmente.
- **una ruta que aquí no existe**: un programa que aquel equipo tenía y este no. Es solo un aviso: impórtalo igualmente si estás a punto de instalarlo.

Nada de esto impide importar; está ahí para que nada llegue por sorpresa. Los comandos importados empiezan con cero usos, porque esos usos ocurrieron en el otro equipo.

## Sustituciones

Las sustituciones son fragmentos de texto que, al escribir su nombre de archivo en la caja de texto, se copian al portapapeles.

Para usarlas hay que crear archivos .txt dentro de la carpeta snippets de la aplicación. En modo sustituciones el botón Añadir te crea una, Editar cambia la que tengas seleccionada y Eliminar la borra; "Abrir carpeta de sustituciones" abre esa carpeta en el explorador de archivos.

El nombre del archivo es el acceso abreviado (sin la extensión .txt) y el contenido es lo que se copia.

Por ejemplo, con un archivo email.txt que contenga mi_email@gmail.com, basta con escribir "email" en la caja y pulsar Intro para tener tu email en el portapapeles.

Para acceder a las sustituciones debes estar en modo sustituciones: escribe un guion (-) en la caja. Desaparecerán los comandos y aparecerán las sustituciones.

Para volver a comandos, escribe un punto (.). En cualquier caso, cada vez que se invoca con el atajo del lanzador la aplicación arranca en modo comandos, así que no hace falta hacer nada.

### Sustituciones que preguntan

Una sustitución se copia tal cual, y eso cubre una firma. Lo que no cubre es el correo que mandas dos veces por semana cambiando dos palabras: una sustitución por informe, si el texto tiene que ir literal.

Escribe esas dos palabras como `{{un nombre}}` y la sustitución pasa a ser una plantilla. Al pulsar Intro, en lugar de copiarse, la ventana se queda abierta y te va pidiendo cada una, igual que hace un comando con su `{{query}}`: los mismos sonidos, la misma numeración, Escape para salirte, y el texto ya relleno en el portapapeles en cuanto entra la última respuesta.

```
snippets/informe.txt:

Hola, te envío el informe de {{informe}}, solicitado el {{fecha de solicitud}}.
Un saludo.
```

Eso hace dos preguntas —"informe, parámetro de consulta 1", "fecha de solicitud, parámetro de consulta 2"— y el nombre se dice primero, porque el nombre es lo que te indica qué escribir.

Una sola regla decide qué se pregunta y qué no: **un nombre que Launchtype conoce se rellena, y uno que no conoce se pregunta.** Lo que conoce es [todo lo de arriba](#rutas-portables-variables): las carpetas y navegadores de este equipo, el `{{date}}`/`{{fecha}}`/`{{time}}`/`{{hora}}` del reloj, y tus propias variables. Así que `{{fecha}}` es hoy sin preguntar, `{{firma}}` es tu firma sin preguntar, y `{{informe}}` —que no es el nombre de nada— es una pregunta.

Un nombre se pregunta **una vez** por muchas veces que aparezca, y se rellena en todas. Para eso sirve ponerle nombre: `{{nombre}}` tres veces en una carta es una cosa dicha tres veces, no tres cosas que escribir. Ni las mayúsculas ni los espacios importan: `{{Informe}}`, `{{ informe }}` e `{{INFORME}}` son una sola pregunta, y se te pide con la primera forma que hayas escrito.

`{{query}}` es la excepción, y conserva el significado que tiene en un comando: una pregunta por cada uno, en el orden en que aparecen, escribas los que escribas.

Las preguntas se buscan también dentro de tus propias variables, así que una variable que lleve `{{nombre}}` hace que todas las sustituciones que la usan pregunten por el nombre.

Nada se codifica ni se reescribe camino del portapapeles: una sustitución es texto, y llega tal como lo escribiste.

Los diálogos Añadir y Editar sustitución cuentan todo esto en una línea encima de la caja de contenidos, y tienen un botón "Insertar variable..." con el reloj, tus variables y la forma de escribir una nueva.

## Historial del portapapeles

El historial del portapapeles se abre escribiendo ? (signo de interrogación) en la caja. Muestra hasta 50 elementos de texto que hayas copiado y se conserva entre reinicios.

Solo funciona con elementos de texto, no con rutas de archivos u otros formatos.

## Lanzador de juegos de Steam

El modo de juegos de Steam se abre escribiendo , (coma) en la caja. Este modo escanea tu biblioteca de Steam en busca de juegos instalados y te permite lanzarlos directamente.

El escáner busca los juegos instalados en la carpeta de la biblioteca de Steam (por defecto: C:\Program Files (x86)\Steam\steamapps) analizando los archivos appmanifest. Puedes indicar una ruta personalizada con el parámetro `-l` o desde el diálogo de Ajustes.

Estando en modo Steam, puedes buscar juegos por nombre con búsqueda difusa igual que con los comandos. Al seleccionar un juego se lanza a través de Steam.

Los juegos pueden tener accesos abreviados, igual que las aplicaciones en el modo `@`: selecciona un juego, pulsa Editar (Alt+E), escribe el acceso abreviado y pulsa Aceptar. A partir de entonces, escribir exactamente ese acceso abreviado en el modo `,` deja ese juego como único resultado, y la lista lo muestra detrás del nombre. Vaciar el campo quita el acceso abreviado, y también lo quita Eliminar sobre el juego — que solo borra el acceso abreviado, nunca el juego. Cada acceso abreviado pertenece a un solo juego. Se guardan en `steam_shortcuts.json` junto a `commands.json`, asociados al appid del juego y no a su nombre, así que sobreviven a los reescaneos y a los juegos que cambian de nombre.

### Juegos de Steam no instalados

Escribir `;` (punto y coma) lista por orden alfabético los juegos que tiene tu cuenta de Steam y no están instalados, e Intro sobre uno abre el diálogo de instalación del propio Steam (`steam://install/<appid>`), donde eliges la unidad y empiezas la descarga. La búsqueda funciona igual que en el modo `,`.

Launchtype pregunta a Steam qué juegos tiene la cuenta, y para eso hace falta una clave de la API web de Steam. La primera vez que entras en `;` te la pide; el diálogo tiene un botón que abre [steamcommunity.com/dev/apikey](https://steamcommunity.com/dev/apikey), donde Steam te da una clave con la sesión iniciada (pide un nombre de dominio; sirve cualquiera). La clave se guarda en `settings.json`, y se cambia desde el diálogo de Ajustes. Una clave que Steam rechaza se olvida, así que la próxima vez se vuelve a pedir.

La cuenta es la última que inició sesión en el Steam al que pertenece tu biblioteca, leída del `config/loginusers.vdf` de Steam. Cuando no se puede leer —por ejemplo, porque la biblioteca está en otra unidad— el diálogo pide también la cuenta: un SteamID64, una URL de perfil o un nombre de URL personalizada. Ajustes tiene el mismo campo, para apuntar el modo a otra cuenta.

Un juego cuenta como instalado cuando su appmanifest está en la biblioteca configurada o en cualquier otra biblioteca que liste el `libraryfolders.vdf` de Steam, así que los juegos de una segunda unidad no se vuelven a ofrecer. Steam solo comparte la lista de una cuenta cuyos detalles de juegos son públicos, o con la clave de esa misma cuenta.

### Desinstalar juegos de Steam

Escribir `)` (cierre de paréntesis) lista los juegos de Steam instalados en cualquiera de las bibliotecas de Steam, los más grandes primero, cada uno con el espacio que ocupa (`Portal 2, 12.5 GB`). El tamaño es el que Steam apunta en el appmanifest del juego, así que no se mide nada en disco y la lista sale al instante. Intro sobre un juego abre la confirmación de desinstalación del propio Steam (`steam://uninstall/<appid>`); no se borra nada hasta que confirmas allí. Escribir busca por el nombre del juego.

Para volver a comandos, pulsa la tecla punto (.).

## Aplicaciones

El modo aplicaciones se abre escribiendo @ (arroba) en la caja. Lista todos los programas instalados en este equipo — sin añadir nada, sin configurar nada — y lanzar uno funciona igual que lanzar un comando: escribe lo suficiente de su nombre para que aparezca, llega a él con las flechas y pulsa Intro.

De dónde sale la lista depende de la plataforma:

- **Windows**: la carpeta Aplicaciones del shell, la misma carpeta virtual que abre `shell:AppsFolder` y en la que busca el menú Inicio. Eso incluye los programas de escritorio (todo lo que tenga entrada en el menú Inicio), las aplicaciones de la Microsoft Store y otras empaquetadas, y las entradas del panel de control que Windows genera — Administrador de tareas, Administración de impresión, los símbolos del sistema de Visual Studio. Cada una se lanza a través del mismo shell que la listó, así que una aplicación de la Store arranca igual que desde el menú Inicio, y un programa lanzado así nunca se eleva solo porque Launchtype lo esté.
- **macOS**: todos los paquetes de aplicación del índice de Spotlight, más un recorrido de `/Applications`, `/System/Applications` y `~/Applications` (un nivel dentro de sus subcarpetas) para equipos con la indexación desactivada. Los paquetes se lanzan con `open`, que es la única forma admitida de arrancar uno.

No se filtra nada por parecer poco interesante. Si el menú Inicio o el Launchpad llegan a algo, `@` también llega, incluidos archivos de ayuda y desinstaladores.

Los juegos de Steam son la única excepción: ya tienen su propio modo `,`. Windows coloca un acceso directo en el menú Inicio junto a cada juego instalado — 78 de 433 filas en el equipo donde se escribió esto — así que sin esto `@` leería la biblioteca entera por segunda vez. Todo lo que se lance con una URL `steam://` se deja a `,`; Steam en sí es un programa como cualquier otro y se queda.

La búsqueda ignora los acentos tanto de lo que escribes como de lo que hay en la lista, porque estos nombres llegan en el idioma en el que corre el sistema: en un Windows en español, `administracion` encuentra "Administración de equipos" sin tocar las teclas de acentos. La lista se ordena igual, de modo que los nombres acentuados quedan junto a sus vecinos y no detrás de la "z".

Con cientos de programas instalados, una búsqueda corta puede dejar una docena de filas por encima de la que buscas. Dale a esa aplicación un acceso abreviado: selecciónala, pulsa Editar (Alt+E), escribe el acceso abreviado y pulsa Aceptar. A partir de entonces, escribir exactamente ese acceso abreviado en el modo `@` deja esa aplicación como único resultado, igual que el acceso abreviado de un comando en el modo comandos, y la lista lo muestra detrás del nombre. Vaciar el campo en ese mismo diálogo quita el acceso abreviado, y también lo quita Eliminar sobre la aplicación — que solo borra el acceso abreviado, nunca la aplicación. Cada acceso abreviado pertenece a una sola aplicación. Se guardan en `app_shortcuts.json` junto a `commands.json`, asociados a la identidad de la aplicación y no a su nombre, así que sobreviven a los reescaneos y a las entradas del menú Inicio que cambian de nombre.

La lista se lee una vez en segundo plano al arrancar Launchtype y, a partir de ahí, aparece al instante. Cada vez que entras al modo se vuelve a comprobar en segundo plano, lo que tarda unos cientos de milisegundos, así que un programa instalado esta mañana está ahí sin reiniciar Launchtype: si se ha instalado o quitado algo desde tu última visita, la lista se actualiza, y también los resultados de lo que hayas escrito hasta ese momento. Mientras la recorres con las flechas no se toca; el cambio aparece la próxima vez que escribas algo o entres al modo.

Aquí el botón Copiar pasa a llamarse "Copiar ruta" y copia la ruta al ejecutable de la aplicación seleccionada, no a su acceso directo; lo mismo hace el botón Copiar Argumentos, que pasa a llamarse "Copiar archivo del programa (Alt+O)". Es útil para convertir en comando guardado algo que has encontrado con `@`. En Windows la ruta es aquella a la que la carpeta Aplicaciones dice que apunta la entrada, así que funciona incluso con programas cuya identidad no revela nada: Firefox aparece con el id opaco `308046B0AF4A39CB` y aun así da `C:\Program Files\Mozilla Firefox\firefox.exe`. Las aplicaciones de la Store y demás empaquetadas no tienen esa ruta — Windows las arranca por identidad, y sus archivos viven en una carpeta `WindowsApps` protegida con un nombre que cambia en cada actualización — así que en esos casos se dice "Esta aplicación no tiene ningún archivo de programa que copiar". En macOS la ruta es el paquete `.app`, que es lo que un Mac entiende por la aplicación.

Para volver a comandos, pulsa la tecla punto (.).

## Desinstalar aplicaciones

Escribir `(` (apertura de paréntesis) lista todos los programas instalados en este equipo, los más grandes primero, cada uno con el espacio que ocupa (`Visual Studio Community 2026, 8.3 GB`), e Intro sobre uno empieza a desinstalarlo. Escribir busca por el nombre del programa.

No se lee nada al arrancar, ni hasta que entras al modo. Entonces la lista se carga en segundo plano, con una fila "Buscando las aplicaciones instaladas" en su lugar mientras tanto (alrededor de un segundo), y cuando está lista se anuncia cuántas aplicaciones hay. Se guarda para las siguientes visitas, y se vuelve a cargar después de una desinstalación, o al pulsar Intro sobre "Volver a cargar la lista de aplicaciones instaladas", al final de la lista.

De dónde sale la lista:

- **Windows**: los programas que Configuración muestra en Aplicaciones instaladas. Es decir, las entradas de desinstalación del registro (para todos los usuarios, de 64 y 32 bits, y solo para ti), más las aplicaciones de la Microsoft Store instaladas para ti. Se dejan fuera las actualizaciones, los componentes ocultos del sistema y las partes de Windows, y también los juegos de Steam, de los que se encarga `)`. El tamaño es el que el programa apuntó al instalarse; si no apuntó ninguno, se mide su carpeta de instalación.
- **macOS**: los paquetes de aplicación de `/Applications` y `~/Applications` (un nivel dentro de sus subcarpetas), cada uno medido en disco.

Qué hace Intro:

- En un programa de escritorio arranca su propio desinstalador, el mismo que arranca Configuración, y este pregunta antes de borrar nada. Un programa de Windows Installer (MSI) va directo a la pregunta "¿Está seguro de que desea desinstalar este producto?" en vez del asistente de modificar o reparar. La ventana se oculta, y un desinstalador que necesita permisos de administrador muestra el aviso de UAC.
- Una aplicación de la Store, o una aplicación de Mac, la quita el sistema sin preguntar, así que Launchtype pregunta antes. Sí la desinstala (en un Mac, la mueve a la Papelera, desde donde se puede recuperar) y avisa cuando ha terminado.

La lista desplegable "Ordenar aplicaciones por", detrás de la lista y visible solo en este modo, como la de ordenar en el modo comandos, ordena por tamaño (los más grandes primero, la opción por defecto), nombre, fecha de instalación (las más recientes primero) o editor. Al ordenar por fecha o por editor, cada fila dice también su fecha o su editor, para que se oiga por qué está donde está. La elección se recuerda.

Para volver a comandos, pulsa la tecla punto (.).

## Administrador de tareas

Escribir `<` (menor que) lista los programas que se están ejecutando, e Intro sobre uno lo finaliza. Un programa que se está ejecutando varias veces es una sola fila que dice cuántas instancias tiene (`chrome, 1.5 GB, 12 instancias`), y al finalizarlo se finalizan todas. Escribir busca por el nombre del programa.

La ventana se queda abierta y dice qué ha pasado. Después la caja queda vacía y con el foco, así que pulsar Intro dos veces nunca finaliza una segunda tarea: sin nada escrito, Intro en la caja no finaliza nada hasta que hayas ido a una tarea con las flechas.

**Se finaliza en el acto, y lo que no hayas guardado en ese programa se pierde.** En Windows se termina el programa, igual que hace "Finalizar tarea" en el Administrador de tareas. En macOS primero se le pide que se cierre, y se le obliga si sigue ahí tres segundos después.

Launchtype lo intenta primero con tus propios permisos. Si así el programa no se deja finalizar, porque es de otro usuario o se ejecuta como administrador, Launchtype pide permisos de administrador: el aviso de UAC en Windows, el diálogo de la contraseña en macOS. Si dices que no, el programa sigue en marcha. Algunos programas de seguridad se protegen incluso de un administrador, y de esos se avisa que no se han podido finalizar.

La lista desplegable "Ordenar tareas por", detrás de la lista, ordena por memoria (la opción por defecto), CPU, nombre o número de instancias. Al ordenar por CPU, cada fila dice qué parte de todo el ordenador está usando en lugar de su memoria. La elección se recuerda. El uso de CPU se mide durante una quinta parte de segundo al entrar al modo, así que es lo que cada programa estaba usando en ese momento.

La lista no cambia mientras la lees. Se vuelve a leer después de finalizar una tarea, y al escribir `<` otra vez.

Se dejan fuera los programas sin los que el ordenador no puede funcionar, porque finalizar uno bloquea el equipo o cierra tu sesión: en Windows `csrss`, `lsass`, `services`, `smss`, `svchost`, `wininit`, `winlogon` y los procesos propios del sistema; en macOS `kernel_task`, `launchd`, `loginwindow` y `WindowServer`. También el propio Launchtype, que tiene un botón Salir.

Para volver a comandos, pulsa la tecla punto (.).

## Perfiles de Chrome

Escribe `&` (y comercial) para ver los perfiles que tiene Google Chrome en este equipo, cada uno con la cuenta que tiene la sesión iniciada. Pulsa Intro en uno para cambiar a él. Chrome no se abre en ese momento: se abrirá con ese perfil la próxima vez que lo abra un comando, y vuelves al modo comandos, listo para ejecutar uno.

El perfil en uso lleva la marca "actual" y sigue en uso hasta que elijas otro. La última fila, "El perfil que Chrome usó por última vez", vuelve a dejar que decida Chrome.

La elección se aplica a los comandos que ejecutan `{{chrome}}`, o el Chrome instalado por su ruta completa. Un comando que ya lleva `--profile-directory` entre sus argumentos conserva su propio perfil. No se aplica a `{{browser}}`, porque esos enlaces los abre el sistema y no se le puede indicar un perfil, ni al Chrome que abras desde fuera de Launchtype.

Para salir sin cambiar, pulsa la tecla punto (.).

## Capturas de pantalla

El modo de capturas de pantalla se abre escribiendo ' (apóstrofo) en la caja. La ventana se oculta antes de capturar, así que Launchtype nunca sale en la imagen. Hay ocho acciones, cada una con un número como acceso abreviado:

1. capturar la ventana activa al portapapeles.
2. capturar toda la pantalla al portapapeles.
3. describir la ventana activa.
4. describir toda la pantalla.
5. explorar las regiones de la ventana activa.
6. explorar las regiones de toda la pantalla.
7. recortar una región concreta de la ventana activa.
8. recortar una región concreta de toda la pantalla.

Las dos primeras simplemente copian el archivo JPEG resultante al portapapeles para que puedas pegarlo en cualquier aplicación que acepte imágenes.

**Describir** envía la captura a una IA y lee en voz alta una descripción escrita para alguien que no puede ver la pantalla.

**Explorar regiones** pide a la IA hasta 8 zonas interesantes de la captura (diálogos, barras de herramientas, áreas de texto, grupos de botones...) y las pone en una lista. Al seleccionar una, la imagen se recorta a esa región y el recorte se copia al portapapeles.

**Recortar una región concreta** pregunta qué buscar en un diálogo con un único campo — escribe algo como `el botón aceptar` y pulsa Aceptar, o pulsa Cancelar para dejarlo. Si la IA lo encuentra, el recorte acaba en el portapapeles; si no, te dice por qué.

Las funciones de IA usan **tu sesión existente de Claude o de ChatGPT**, no una clave de API: primero el token OAuth de Claude Code de `~/.claude/.credentials.json`, y como alternativa el token de la CLI de Codex en `~/.codex/auth.json`. Si no hay ninguno, la aplicación te lo dice. El modelo que se usa con Claude se elige en el diálogo de Ajustes.

Aquí nada falla en silencio. Cuando algo sale mal en la captura, al guardarla o en la llamada a la IA — no hay sesión iniciada, ha caducado, no hay red, el disco está lleno, la IA no encuentra el elemento — el motivo se lee en voz alta *y* se muestra en un diálogo de error, que vuelve a sacar la ventana para que el mensaje no pase desapercibido.

Para volver a comandos, pulsa la tecla punto (.).

## Temporizadores

El modo de temporizadores se abre escribiendo `[` (corchete izquierdo) en la caja. Hay dos tipos, que se eligen en el desplegable **Tipo** del diálogo:

- Un **temporizador** cuenta atrás durante unos minutos y luego te avisa.
- Un **cronómetro** no tiene final: una vez iniciado, reproduce su sonido cada tantos segundos, minutos u horas hasta que lo detienes. Pueden funcionar varios a la vez; para una presentación, por ejemplo, uno que suene cada minuto y otro, con un sonido distinto, cada cinco.

Añade uno con el botón Añadir, o modifícalo con el botón Editar. El diálogo permite configurar:

- Un **título** y una **descripción** (que se anuncian por el lector de pantalla cuando salta un temporizador; un cronómetro solo anuncia su título y el tiempo).
- El **tipo**: temporizador o cronómetro. Los campos del otro tipo quedan desactivados.
- Para un temporizador, el número de **minutos** de la cuenta atrás y una casilla de **repetición**.
- Para un cronómetro, cada cuánto suena: un número y una unidad (**segundos**, **minutos** u **horas**).
- Un **sonido**, elegido entre los tonos incluidos en `sounds/timers/` para los temporizadores o en `sounds/stopwatch/` para los cronómetros (golpes y marcas cortas, para que uno pueda sonar cada segundo). Selecciona «Archivo personalizado...» para usar cualquier .wav de tu sistema con Examinar, o «Sin sonido» para el pitido del sistema. Cada opción suena al llegar a ella, así que puedes recorrer la lista con las flechas para escuchar los tonos.

Cuando salta un temporizador se anuncian su título y su descripción y su sonido —o el pitido— suena una vez. Un cronómetro reproduce su sonido cada vez y anuncia su título y cuánto tiempo lleva en marcha («charla: 5 minutos»). Si pulsas Ctrl+Alt+Espacio (Ctrl+Cmd+Espacio en Mac) mientras suena un temporizador o una alarma, solo se detiene el sonido; la ventana no aparece. Cuando dos cronómetros suenan en el mismo segundo, se oye el del intervalo más largo, tanto el sonido como el anuncio.

Editar un temporizador que está contando reinicia la cuenta atrás con los nuevos minutos. Editar un cronómetro en marcha lo mantiene en marcha con el nuevo intervalo.

Los temporizadores aparecen en la lista con su estado actual:

- Los **no repetitivos** aparecen como `parado` hasta que se inician. Al ejecutarlos (Intro o Alt+R) empieza la cuenta atrás; ejecutarlos de nuevo mientras cuentan **reinicia** el temporizador. Se disparan una vez y se detienen.
- Los **repetitivos** se disparan cada X minutos hasta que se desactivan. Vienen **activados** por defecto, y ejecutarlos (Intro o Alt+R) los **alterna** entre activado y desactivado.
- Los **cronómetros** aparecen como `detenido` hasta que se inician, también después de reiniciar Launchtype. Ejecutarlos (Intro o Alt+R) los **alterna** entre en marcha y detenido; mientras funcionan muestran cuánto tiempo llevan. El tiempo avanza mientras el foco está en el campo de entrada; con el foco en la lista las filas no cambian, para no molestar al lector de pantalla.

Los temporizadores creados antes de que existieran los cronómetros se cargan igual, y `timers.json` los guarda con el mismo formato; un cronómetro se guarda como una entrada propia, con `"type": "stopwatch"`.

Para volver a comandos, pulsa la tecla punto (.).

## Alarmas

El modo de alarmas se abre escribiendo `]` (corchete derecho) en la caja. Las alarmas se disparan una vez al día a una hora concreta en formato de 24 horas.

Añade una con el botón Añadir, o modifícala con el botón Editar. El diálogo permite configurar:

- Un **título** y una **descripción** (que se anuncian por el lector de pantalla al dispararse).
- La **hora** (0-23) y los **minutos** (0-59).
- Un **sonido**, elegido entre los tonos incluidos en `sounds/alarms/`. Selecciona «Archivo personalizado...» para usar cualquier .wav de tu sistema con Examinar, o «Sin sonido» para el pitido del sistema. Cada opción suena al llegar a ella, así que puedes recorrer la lista con las flechas para escuchar los tonos.

Al saltar una alarma se anuncian su título y su descripción, y su sonido —o el pitido— se repite hasta que pulsas Ctrl+Alt+Espacio (Ctrl+Cmd+Espacio en Mac). Las alarmas son los únicos avisos que se repiten: una que salte mientras estás lejos del teclado sigue sonando cuando vuelves. Mientras suena, el atajo solo la calla, aunque haya un diálogo abierto; púlsalo otra vez para mostrar la ventana.

Editar una alarma mantiene su estado de activada o desactivada.

Las alarmas aparecen en la lista con su hora y si están `activada` o `desactivada`. Ejecuta una alarma (Intro o Alt+R) para alternar su estado.

Para volver a comandos, pulsa la tecla punto (.).

## Notas de Notebrook

El modo Notebrook se abre escribiendo `#` (almohadilla) en la caja. Permite mandar una nota rápida a tu cuenta de [Notebrook](https://notebrook.com) sin salir del lanzador.

Escribe la nota y pulsa Intro (o Alt+R). La nota se publica en un canal llamado **feeds**, que se crea automáticamente la primera vez si no existe. Se recortan los espacios sobrantes y no se envía nada si el campo está vacío.

La primera vez que envíes una nota se te pedirán la **URL del servidor** y el **token** en un diálogo de dos campos. Se guardan localmente en `settings.json` (que está en .gitignore, así que nunca se sube al repositorio) y se reutilizan después. Si el token deja de ser válido, las credenciales guardadas se borran y se te volverán a pedir en el siguiente intento.

Al terminar, la aplicación anuncia si la nota se envió o, si algo falló, el motivo (error de red, URL incorrecta, token no autorizado, etc.).

Para volver a comandos, pulsa la tecla punto (.).

## Google Calendar

Pulsa `%` (porcentaje) para ver lo que hay en tu Google Calendar desde hoy hasta dentro de 30 días, empezando por lo más cercano, y para añadir eventos. Escribe para buscar entre los eventos; intro sobre uno lo vuelve a leer.

Para añadir un evento, pulsa el botón Añadir (Alt+A). El campo de entrada pide el título y luego el día. El año va siempre primero, y el orden del mes y el día sigue el ajuste **Formato de fecha**:

| Escribes | Orden EE. UU. (predeterminado) | Orden europeo |
| --- | --- | --- |
| `25` | el día 25 de este mes | el día 25 de este mes |
| `0925` / `2509` (o `925` / `509`) | el 25 de septiembre de este año | el 25 de septiembre de este año |
| `20260925` / `20262509` | una fecha completa | una fecha completa |

Todos los eventos se crean a las 8:00 y duran 30 minutos, así que te avisa el recordatorio que tenga configurado tu calendario. Un día que no existe se rechaza y se queda en el campo para que lo corrijas. Un día que ya ha pasado (escribir `5` un día 14 significa el 5 de este mes) muestra un aviso, porque el calendario nunca te lo recordará: elige **Continuar** para añadirlo igualmente o **Volver a escribir la fecha** para escribir otra. Escape abandona el evento.

Para cambiar un evento, selecciónalo y pulsa el botón Editar (Alt+E). Vuelven las mismas dos preguntas, cada una con lo que tiene ahora el evento, seleccionado para que al escribir se sustituya y con intro solo se conserve. Un día nuevo mueve el evento a la misma hora y con la misma duración; un evento de día completo sigue siéndolo.

### Configuración

Launchtype no usa ningún proyecto de Google Cloud ni inicio de sesión. Se comunica con un pequeño script de Google Apps Script que implementas con tu propia cuenta, y que solo puede leer y escribir tu calendario. La primera vez que pulsas `%`, el script se copia al portapapeles y un diálogo te guía:

1. Abre Apps Script (el diálogo tiene un botón para ello) con tu sesión de Google iniciada. Se abre un proyecto nuevo.
2. Selecciona todo lo que hay en el editor, pega el script encima y guarda.
3. Elige **Implementar**, **Nueva implementación**, tipo **Aplicación web**. Ejecutar como: **Yo**. Quién tiene acceso: **Cualquier usuario**. Implementar.
4. Autorízalo. Google avisará de que la aplicación no está verificada porque es tu propio script: elige **Configuración avanzada** y luego ir al proyecto.
5. Copia la URL de la aplicación web y pégala en el diálogo.

"Cualquier usuario" solo significa que la URL responde sin iniciar sesión en Google. Cada petición tiene que llevar además un secreto que Launchtype genera y escribe en el script. La URL y el secreto se guardan en `settings.json`, que nunca se sube al repositorio. El script también está en [`crates/launchtype-core/data/google-calendar.gs`](crates/launchtype-core/data/google-calendar.gs). Usa tu calendario predeterminado.

## Datos en tiempo real

El modo de datos en tiempo real se abre escribiendo `+` (signo más) en la caja. Ofrece valores en directo obtenidos de APIs públicas gratuitas en el momento de seleccionarlos:

- `btc`: precio del bitcoin en euros (CoinGecko)
- `eth`: precio del ethereum en euros (CoinGecko)
- `usd`: cuánto valen 1000 euros en dólares estadounidenses (tipos del Banco Central Europeo)
- `oil`: precio del barril de petróleo brent (Yahoo Finance)
- `gold`: precio de la onza de oro (Yahoo Finance)
- `ibex`: índice bursátil IBEX 35 (Yahoo Finance)
- `w`: el tiempo actual en tu ubicación (geolocalizada por IP, datos de Open-Meteo)
- `news`: titulares de portada de El País
- `cat`: titulares de Catalunya de La Vanguardia
- `vila`: titulares en catalán de VilaWeb
- `bbc`: titulares internacionales de la BBC
- `cc`: tu uso de la suscripción de Claude (límites de sesión y semanales, leídos de la sesión local de Claude Code — no hace falta clave de API)
- `ca`: el gasto y los límites de tu clave de la API de Claude (ver [Uso de la API de Claude](#uso-de-la-api-de-claude) más abajo)
- `co`: tus límites de uso de OpenAI Codex (leídos de la sesión local de la CLI de Codex — no hace falta clave de API)
- `11`: los créditos que quedan en tu cuenta de ElevenLabs (ver [Créditos de ElevenLabs](#créditos-de-elevenlabs) más abajo)
- `t`: las temperaturas, velocidades de ventilador y GPU de tu ordenador (ver [Temperaturas del ordenador](#temperaturas-del-ordenador) más abajo)

Pulsa Intro (o Alt+R) sobre un elemento: la aplicación anuncia "Obteniendo..." y a continuación lee el valor en directo por el lector de pantalla en cuanto llega. La ventana permanece abierta para que puedas consultar varios valores seguidos. Si una consulta falla (sin red, servicio caído), se anuncia el motivo.

Todas las fuentes en línea son gratuitas y no requieren clave de API ni cuenta, salvo `ca` y `11`, que informan de una cuenta tuya y piden su clave de API.

Para volver a comandos, pulsa la tecla punto (.).

### Uso de la API de Claude

El elemento `ca` es para quien paga la API de Claude por tokens en lugar de (o además de) por suscripción. La primera vez que lo usas, un diálogo pide una clave de la API de Claude de console.anthropic.com; se guarda localmente en `settings.json`, como los demás tokens, y se puede cambiar después en Ajustes. Lo que se lee depende del tipo de clave:

- Una clave normal (`sk-ant-api03-...`) solo puede ver sus propios límites de peticiones, así que la aplicación envía la petición más pequeña posible (un token de salida de Haiku, alrededor de una millonésima de dólar) y lee las cabeceras de límites de la respuesta: *"API de Claude: quedan 9999 de 10000 peticiones por minuto, quedan 12000000 de 12000000 tokens por minuto, los límites se reinician en menos de un minuto"*.
- Una clave de administrador (`sk-ant-admin...`, creada por un administrador de la organización en la consola) puede leer el informe de costes de la organización, así que oyes el gasto de este mes y la parte de hoy: *"API de Claude: 12,85 dólares gastados este mes, 0,5 hoy"*. Las claves de administrador no pueden enviar mensajes, así que no hay límites de peticiones que leer.

El saldo de crédito prepagado restante no lo expone la API en absoluto; la página de facturación de la consola es el único sitio donde verlo. Una clave rechazada por ambos extremos se olvida, de modo que la siguiente consulta pide una nueva.

### Créditos de ElevenLabs

El elemento `11` te dice cuántos créditos quedan en tu cuenta de ElevenLabs, cuándo se renuevan y qué plan tienes: *"ElevenLabs: quedan 82108 de 121000 créditos, los créditos se renuevan en 17 días 3 horas, plan creator"*. Consultarlo no gasta créditos.

La primera vez que lo usas, un diálogo pide una clave de la API de ElevenLabs de elevenlabs.io; se guarda localmente en `settings.json` y se puede cambiar después en Ajustes. Si la clave está restringida, necesita acceso a "User"; si no lo tiene, Launchtype lo dice y conserva la clave, así que basta con editarla en elevenlabs.io y volver a probar. Una clave que ElevenLabs rechaza se olvida, de modo que la siguiente consulta pide una nueva.

### Temperaturas del ordenador

El elemento `t` lee los sensores de hardware de forma local (no se envía nada por la red) y lee en voz alta una sola frase con la temperatura de la CPU/sistema, la temperatura de la GPU, las velocidades de los ventiladores y la carga de la GPU — por ejemplo: *"Temperaturas: CPU a 42 grados. GPU NVIDIA GeForce RTX 5070 a 48 grados, ventilador al 30 por ciento, carga al 5 por ciento. Ventilador de CPU a 1200 rpm."*

Reúne lo que tu máquina exponga, de varias fuentes, e informa solo de lo que tenga éxito:

- **GPU NVIDIA** — se lee con `nvidia-smi`, que se instala con el controlador de NVIDIA. Da el nombre de la GPU, la temperatura, el porcentaje del ventilador y la carga. Funciona sin más en cualquier equipo con una tarjeta NVIDIA; no hace falta software adicional.
- **Cualquier GPU** — si no hay controlador de NVIDIA, el nombre del adaptador se lee de Windows para que al menos obtengas "GPU &lt;nombre&gt;".
- **Temperatura de la CPU y rpm de los ventiladores** — Windows **no** expone estos datos a los programas normales. Para leerlos necesitas instalar y ejecutar **LibreHardwareMonitor** con su servidor web activado (ver más abajo). Cuando está en marcha, Launchtype recoge sus lecturas automáticamente; cuando no lo está, la frase de temperaturas simplemente omite esas partes.

#### Instalar LibreHardwareMonitor (opcional, para temperatura de CPU y ventiladores)

LibreHardwareMonitor es un monitor de hardware gratuito y de código abierto. Launchtype no lo incluye ni lo requiere — instálalo solo si quieres temperatura de CPU y rpm de ventiladores en el elemento `t`.

1. **Instálalo.** Lo más fácil es [winget](https://learn.microsoft.com/windows/package-manager/) desde una terminal:

   ```powershell
   winget install --id LibreHardwareMonitor.LibreHardwareMonitor -e
   ```

   O descarga el ZIP manualmente desde la [página de versiones de LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases) y extráelo donde quieras.

2. **Ejecútalo como administrador.** Haz clic derecho en `LibreHardwareMonitor.exe` → *Ejecutar como administrador*. Se necesitan permisos de administrador para que cargue su controlador de kernel y lea las temperaturas de la CPU y las velocidades de los ventiladores.

3. **Activa su servidor web.** En el menú *Options*, abre *Remote Web Server* y pulsa *Run* (el puerto por defecto es 8085). LibreHardwareMonitor sirve entonces todos los sensores como JSON en `http://localhost:8085/data.json`, que es lo que Launchtype lee de forma local — nada sale de tu equipo. El ajuste se recuerda, así que el servidor vuelve a arrancar automáticamente la próxima vez.

4. **Déjalo abierto en segundo plano.** Las lecturas solo están disponibles mientras LibreHardwareMonitor esté en ejecución. En su menú *Options* también puedes activar, para que esté siempre listo tras iniciar sesión:
   - *Run On Windows Startup* (arrancar con Windows)
   - *Start Minimized* (arrancar minimizado)
   - *Minimize To Tray* (minimizar a la bandeja) y *Minimize On Close* (minimizar al cerrar)

OpenHardwareMonitor (el proyecto anterior del que deriva) también funciona — activa su *Remote Web Server* (mismo puerto por defecto 8085) y Launchtype lo leerá igualmente.

## Modo SSH

Escribe `$` en el campo de entrada para abrir una consola remota en el servidor configurado en Ajustes. Launchtype se conecta una vez y mantiene la conexión abierta, así que solo el primer comando paga el coste del saludo inicial.

La autenticación prefiere el archivo de clave privada cuando hay uno configurado, en cualquier formato que acepte OpenSSH, incluidos `-----BEGIN OPENSSH PRIVATE KEY-----` y las claves RSA en PEM antiguas. Si la clave está protegida con una frase de contraseña, se prueba el campo de contraseña como esa frase. Sin archivo de clave, la contraseña se usa para autenticación por contraseña.

Escribe un comando y pulsa intro. La salida estándar vuelve como un elemento de lista por línea, que puedes recorrer con las flechas; pulsar intro sobre una línea con el campo de entrada vacío copia esa línea al portapapeles. Todo lo que el comando haya escrito en la salida de errores se muestra en un aviso con un botón Aceptar.

Todos los comandos se ejecutan en una única consola de inicio de sesión persistente, así que `cd`, las variables exportadas y todo lo que configuren tus scripts de inicio se conserva entre comandos. Al conectar, Launchtype también carga `~/.zshrc` o `~/.bashrc` (con la expansión de alias activada), de modo que los alias y las rutas añadidas al PATH de tu configuración interactiva también funcionan; todo lo que esos scripts escriban en la salida de errores se muestra una vez en un aviso. Una excepción: un `.bashrc` que empiece con una comprobación de interactividad (`case $- in *i*) ;; *) return;; esac`, habitual en Debian y Ubuntu) se sigue saltando a sí mismo; coloca los alias que quieras usar en Launchtype antes de esa comprobación. Sigue sin haber un terminal: los programas que piden datos por teclado o dibujan pantallas completas (vim, top) no funcionarán.

## Estadísticas de uso

El modo de estadísticas se abre escribiendo `!` (signo de exclamación) en la caja. Es una lista de solo lectura que muestra cuántos comandos has ejecutado en total, tus 10 comandos más usados y los 10 menos usados.

Para volver a comandos, pulsa la tecla punto (.).

## Modo emojis

Pulsa `:` (dos puntos) en la caja y escribe lo que *es* el emoji. Los nombres son los mismos que dice tu lector de pantalla, así que "cara sonriendo" encuentra 😀 y "corazón rojo" encuentra ❤️.

No hace falta saberse el nombre oficial. Cada emoji lleva además sus palabras clave de CLDR, así que "risa" llega a "cara llorando de risa" y "café" llega a "bebida caliente". Escribe un par de palabras y la mejor coincidencia queda la primera; pulsa intro para copiar el emoji al portapapeles y pégalo donde estuvieras.

Los nombres y las palabras clave siguen el idioma de la aplicación, y las tildes son opcionales: "corazon" funciona igual de bien que "corazón". La lista muestra solo el nombre, nunca el emoji al lado, porque si no el lector de pantalla leería lo mismo dos veces en cada flecha.

Toda la tabla va compilada dentro del programa: no se descarga nada, y Windows y macOS dan resultados idénticos. Hay casi dos mil emojis y la lista enseña las 200 mejores coincidencias a la vez, así que añade una palabra si lo que buscas todavía no aparece. Las variantes de tono de piel no se incluyen.

## Modo conversión de unidades

Pulsa `=` (igual) en la caja y escribe un número. La lista se convierte en ese número convertido de todas las formas posibles: `100` da "100 grados Celsius = 212 grados Fahrenheit", luego "100 pies = 3048 centímetros", "100 kilogramos = 220.4623 libras" y así hacia abajo, con las conversiones de todos los días primero. Pulsa intro en la que quieras y el número solo se copia al portapapeles, listo para pegar. La ventana se queda abierta, porque después de una conversión suele venir otra.

El número no es una búsqueda: es lo que se convierte. Lo que buscas son las palabras que escribas después. `100 pies cm` va directo a "100 pies = 3048 centímetros", y `70 kg libras` a "70 kilogramos = 154.3236 libras". La primera unidad que nombras es desde la que conviertes, así que `100 cm pies` es el sentido contrario. Las palabras de enlace son opcionales y se entienden en ambos sentidos: `100 cm a pulgadas` funciona igual que `100 cm pulgadas`. Si nombras una sola unidad, como en `2 kg`, la lista primero la convierte a todo lo demás y después convierte todo lo demás a ella.

Las unidades responden tanto a su símbolo como a su nombre, y cada fila te dice cuál es ese símbolo poniéndolo entre paréntesis: "100 centímetros (cm) = 39.3701 pulgadas (in)", "10 millas por hora (mph) = 16.0934 kilómetros por hora (km/h)". Así te enteras de qué escribir recorriendo la lista y no leyendo esta página. Un símbolo con barra funciona de las dos formas, `km/h` o `kmh`. Los paréntesis se omiten cuando el nombre ya lo dice —"1 psi", "42 talla de calzado europea de hombre (eu)" sí lo lleva porque el nombre no dice "eu"—, porque si no se leería dos veces.

Las palabras largas también coinciden por dentro, así que `galón` llega al estadounidense y al imperial; en cambio un símbolo de una o dos letras solo coincide donde empieza una palabra, así que escribir `l` encuentra litros y libras (por "lb") y no arrastra todas las calorías y kelvin que llevan una l en medio.

La coma es un separador decimal (`1,5 kg libras`), el número puede ser negativo (`-40 c f`, la única temperatura en la que las dos escalas coinciden) y el espacio tras el número es opcional (`100pies cm`).

Lo que hay dentro: longitud, masa, temperatura, volumen (métrico, estadounidense e imperial, hasta cucharaditas y tazas), superficie, velocidad, presión, energía, potencia, datos —tanto el gigabyte con el que se vende un disco como el gibibyte con el que lo cuenta el sistema operativo—, tiempo, ángulos, par motor y consumo de combustible, el que va al revés: más millas por galón son menos litros a los 100 km. El mes es el mes gregoriano medio y el año son 365.2425 días, así que "cuántas horas tiene un mes" también tiene respuesta.

También están las tallas de calzado, de hombre y de mujer, entre Europa, Reino Unido, Estados Unidos, Japón, China, Corea, México, Brasil, Rusia, Australia y la India. `42 eu us zapato hombre` lee la fila de la tabla y da "42 talla de calzado europea de hombre = 8.5 talla de calzado estadounidense de hombre"; las tallas que caen entre dos filas de la tabla se interpolan, así que las medias tallas también tienen respuesta. Salen de tablas de equivalencias publicadas y son tan aproximadas como esas tablas: hay países que venden de verdad con las tallas de otro (Australia y la India con las británicas, China y Corea en milímetros Mondopoint), y por eso esas filas coinciden.

Cada conversión es una fórmula compilada dentro del programa, así que el modo no necesita red y da siempre la misma respuesta. Por eso mismo no hay monedas: un tipo de cambio son noticias y no aritmética, y el modo `+` ya trae las que merecen la pena.

Los nombres y las palabras de búsqueda siguen el idioma de la aplicación, así que también puedes escribir `100 ft cm` o `70 kg lb`. La lista enseña las 300 mejores filas a la vez —con solo un número escrito, las conversiones de todos los días primero—, así que añade una palabra si lo que buscas todavía no aparece.

## Caja fuerte cifrada

Pulsa `*` (asterisco) en el campo de entrada para abrir la caja fuerte: contraseñas, códigos de recuperación, claves de licencia y cualquier otra cosa que no debería estar en una sustitución. Funciona igual que el modo sustituciones —escribes, te mueves a la entrada, pulsas Intro y ya está en el portapapeles—, salvo que nada se puede leer hasta que hayas dado la contraseña maestra, y nada se escribe nunca en el disco sin cifrar.

La primera vez que pulses `*` se te pedirá que elijas una contraseña maestra. Esa contraseña no se guarda en ningún sitio, no se puede recuperar y no se puede restablecer: si la pierdes, pierdes la caja fuerte con ella. Todo vive en una carpeta `vault` junto a la aplicación, al lado de `snippets` y las demás, así que viaja con una instalación portable; eso sí, haz la copia de seguridad de la carpeta entera, porque `vault.meta` y las entradas no sirven de nada por separado.

Añadir, Editar y Eliminar funcionan como en el resto de la aplicación. Cada entrada tiene un nombre, un acceso abreviado opcional (una coincidencia exacta te lleva directamente a ella, como en los otros modos) y el secreto en sí, que puede ocupar varias líneas para un bloque de códigos de recuperación o una clave. Eliminar pregunta antes, porque no hay deshacer ni una segunda copia.

Una vez abierta, la caja fuerte se vuelve a bloquear sola tras cinco minutos sin usarla, y la clave se borra de la memoria —no simplemente se ignora— gracias a un temporizador en segundo plano, así que alejarte del ordenador la cierra. Pon el tiempo a 0 en los Ajustes y te pedirá la contraseña maestra en cada copia. "Bloquear la caja fuerte ahora" y "Cambiar la contraseña maestra" están al final de la lista; cambiar la contraseña es instantáneo, porque las entradas no están cifradas con la contraseña en sí (ver más abajo).

### En dos ordenadores

La caja fuerte puede estar en una carpeta que una herramienta de sincronización mantiene igual en dos ordenadores. Tres cosas que conviene saber:

- **Deja que termine la primera sincronización antes de pulsar `*` en el segundo ordenador.** Mientras no haya allí un `vault.meta`, Launchtype ofrece crear una caja fuerte nueva, y avisa de que canceles si ya tienes una en otro sitio. Una caja fuerte nueva tiene su propia clave, y si su `vault.meta` se sincroniza encima del original, ya nada abre las entradas antiguas. Al crear una caja fuerte nunca se sobrescribe un `vault.meta` que ya esté en la carpeta.
- **Si cambias la misma entrada en los dos ordenadores antes de que se sincronicen**, la mayoría de las herramientas conservan las dos versiones. La segunda aparece en la lista como "nombre (copia en conflicto)". Elimina la versión que no quieras, y la que quede pasa a ser la entrada.
- **Los archivos que no se abren se cuentan**, al desbloquear y en una fila al final de la lista. Lo normal es que todavía estén llegando: bloquea la caja fuerte y vuelve a desbloquearla cuando termine la sincronización. Una lista que ya está abierta tampoco se entera de los archivos que llegan después.

### Archivos y carpetas

La caja fuerte también puede guardar documentos junto a las contraseñas: documentos de identidad escaneados, el manual de una impresora, una carpeta de declaraciones de la renta. Pulsa Añadir y elige "Un archivo" o "Una carpeta" en "Esta entrada contiene" (el campo del secreto se desactiva), escribe un nombre y un acceso abreviado opcional, y pulsa Aceptar. Después se te pregunta qué archivo o carpeta. Si dejas el nombre vacío, la entrada toma el nombre del propio archivo. Se cifra una copia; el original se queda donde estaba, así que bórralo tú si no debe quedarse en el disco sin cifrar. Una carpeta se guarda con todo lo que tiene dentro, subcarpetas vacías incluidas; los enlaces que haya dentro no se siguen. Cada archivo o carpeta puede ocupar hasta 200 MB.

Estas entradas aparecen en la lista como "nombre, archivo" o "nombre, carpeta". Pulsar Intro sobre una nunca la abre. Pregunta dónde guardar una copia:

- para un archivo, un diálogo de Guardar con el nombre original ya escrito (pregunta antes de sustituir un archivo que ya exista);
- para una carpeta, un selector de carpetas. La carpeta se vuelve a crear dentro de la que elijas, con su nombre original, o "nombre (2)" si ese ya existe: nunca se mezcla con una carpeta existente ni la sobrescribe.

No se descifra nada en una carpeta temporal ni lo abre otro programa, así que la única copia sin cifrar es la que tú decidiste hacer. Editar cambia el nombre y el acceso abreviado, y Eliminar borra el contenido junto con la entrada.

Las versiones anteriores de Launchtype no conocen estas entradas. Las dejan fuera de la lista y siguen funcionando con el resto de la caja fuerte.

### Importar desde Bitwarden

"Importar un archivo exportado de Bitwarden", al final de la lista, lee un archivo creado con "Exportar caja fuerte" de Bitwarden: la exportación `.json`, la `.csv` o una `.json` protegida con contraseña (se te pide la contraseña de la exportación; funcionan tanto PBKDF2 como Argon2id). Una exportación "restringida a la cuenta" solo la puede abrir Bitwarden, y la exportación `.zip` con adjuntos tampoco se lee; en esos casos, vuelve a exportar.

Cada cosa que merece la pena copiar se convierte en una entrada propia, con el nombre del elemento:

- la contraseña de un inicio de sesión como "GitHub (tú)", y su semilla de autenticación como "GitHub (tú) (código)", que copia el código del momento y no la semilla, también los de Steam Guard;
- el número, el código de seguridad, la caducidad y el titular de una tarjeta;
- cada campo rellenado de una identidad, con la dirección en una sola entrada;
- el texto de una nota segura, las dos mitades de una clave SSH, y las notas y los campos personalizados de texto u ocultos de cualquier elemento.

No se cambia nada de lo que ya hay en la caja fuerte: una entrada cuyo nombre ya existe se omite, así que importar dos veces el mismo archivo no añade nada. Antes de escribir nada se te dice lo que se ha encontrado. Una exportación sin cifrar es toda tu lista de contraseñas en claro, así que borra el archivo cuando termine la importación.

### Copiar, y el portapapeles

Darte una contraseña significa ponerla en el portapapeles, que es un sitio realmente expuesto donde dejarla. Alrededor de cada copia pasan tres cosas:

- **Nunca llega al historial del portapapeles.** Se le dice al vigilante del portapapeles que rechace ese valor exacto *antes* de escribirlo, así que el modo `?` nunca lo lista y nunca acaba en `clipboard_history.json`. Sin esto, cada contraseña que consultaras terminaría en un JSON en texto plano junto a la aplicación.
- **Se marca como secreto.** Así no entra en el historial del portapapeles de Windows (Win+V) ni en el portapapeles sincronizado, y los demás gestores de portapapeles saben que deben dejarlo en paz. El modo `?` respeta la misma marca, así que tampoco registra las contraseñas copiadas desde un gestor de contraseñas que la ponga.
- **Se retira del portapapeles.** Treinta segundos después (configurable en los Ajustes, 0 para desactivarlo), o al salir de Launchtype si eso ocurre antes, se vacía el portapapeles, pero solo si el secreto sigue siendo lo que hay en él, así que lo que hayas copiado mientras tanto no se toca.

### Cómo está cifrada

Merece la pena decirlo claramente, porque "cifrado" por sí solo significa muy poco:

- La contraseña maestra se estira con **Argon2id** a 256 MiB y cuatro pasadas: alrededor de medio segundo por desbloqueo en un equipo normal, y la razón por la que adivinarla sale caro con el hardware que alguien traería para ello. Cada caja fuerte guarda el coste con el que se creó, así que subirlo más adelante no deja inservible una caja fuerte ya existente.
- Eso da una clave maestra que no hace más que desenvolver una **clave de la caja fuerte** aleatoria de 32 bytes; las entradas se sellan con esa. Por eso cambiar la contraseña maestra reescribe un archivo pequeño en vez de volver a cifrarlo todo. También significa que la contraseña antigua sigue abriendo una copia antigua de la caja fuerte, como una copia de seguridad o una versión guardada por un servicio de sincronización: si alguien puede conocerla, borra esas copias y cambia las contraseñas guardadas en la caja fuerte.
- Cada entrada es un archivo aparte sellado con **AES-256-GCM** bajo un nonce aleatorio nuevo, así que manipular uno se detecta en vez de darlo por bueno.
- **Los nombres de las entradas también están dentro del cifrado.** Los archivos se llaman como un uuid aleatorio, no como la entrada, porque un listado de carpeta lleno de `amazon.enc` y `vpn-trabajo.enc` revela casi todo lo que vale una lista de contraseñas. Quien consiga la carpeta sabrá cuántas entradas hay, más o menos cuánto ocupa cada una y cuándo cambió por última vez; nada más. El uuid se autentica junto con el contenido, así que tampoco se pueden intercambiar los archivos entre sí.
- **Las fechas son las reales.** La fecha de modificación de cada archivo es la del último cambio de esa entrada, y Launchtype no la toca para nada más: desbloquear la caja fuerte o copiar un secreto deja todas las fechas de modificación como estaban. Las herramientas de sincronización dependen de eso para llevar la caja fuerte entre dos ordenadores. A cambio, quien consiga la carpeta puede ver cuándo cambió cada entrada por última vez, aunque no cuál es.
- El texto descifrado solo existe en memoria, en búferes que se borran solos al liberarse, y solo se descifra un secreto cada vez: al desbloquear se leen los nombres, no los secretos.
- Un archivo o una carpeta va en un archivo `<uuid>.blob` junto a su entrada, sellado con AES-256-GCM en trozos de 64 KiB bajo una clave aleatoria creada solo para ese archivo. Esa clave se guarda únicamente dentro del contenido cifrado de su propia entrada, así que un blob solo se abre a través de su entrada. El nonce de cada trozo lleva su posición y si es el último, así que reordenar, intercambiar o recortar trozos se detecta. Una carpeta se comprime en zip directamente dentro del cifrado; el zip nunca está en el disco sin cifrar. Quien tenga la carpeta de la caja fuerte sabrá más o menos cuánto ocupa cada documento, pero no su nombre ni su tipo.

## Modos de dispositivos de audio

Pulsa `{` (abrir llave) para ver los dispositivos que graban, o `}` (cerrar llave) para los que reproducen: altavoces, auriculares, AirPods, interfaces USB, dispositivos virtuales. El que usa el sistema ahora mismo lleva la marca "actual". Escribe para filtrar por nombre y pulsa intro sobre un dispositivo para que pase a ser el predeterminado del sistema. La ventana se queda abierta y dice a cuál has cambiado, así que puedes cambiar el otro sentido justo después.

En el modo `}` cada salida suena con un pitido corto (una décima de segundo de La 440) en cuanto se selecciona, tanto si llegas con las flechas como escribiendo. El pitido sale solo por ese dispositivo y no toca el predeterminado, así que puedes averiguar cuál de tres auriculares con nombres parecidos es el que llevas puesto antes de cambiar.

En Windows el cambio abarca los tres usos que fija el panel de Sonido (consola, multimedia y comunicaciones), así que las llamadas también lo siguen.

## ¿Funciona?

Pulsa `"` (comillas dobles: Mayús+2 en un teclado español, Mayús+' en uno estadounidense), pega un enlace, una dirección de correo o una ruta de archivo en la caja y pulsa intro. La ventana sigue abierta y la respuesta se anuncia cuando llega, con el sonido de coincidencia si funciona y el de error si no. Lo que no se puede confirmar cuenta como que no funciona, y también lo que no se puede comprobar en absoluto, como un texto que no es ninguna de las tres cosas; ese se queda en la caja para corregirlo.

Las respuestas también se añaden al principio de la lista, hasta que se cierra Launchtype. Intro con la caja vacía vuelve a comprobar la fila seleccionada.

- **Enlaces**: se piden como lo haría un navegador, siguiendo las redirecciones, y solo se leen las cabeceras, así que un enlace a un archivo grande no descarga nada. La dirección se puede escribir sin `https://`. Si un enlace acaba en otro sitio, se dice dónde: un documento privado que te manda a una página de inicio de sesión "funciona", pero te enterarás. Los sitios suelen rechazar las peticiones automáticas, así que un 403 o un 429 se anuncia como "sin confirmar" y no como roto. Un sitio que muestra una página de "no encontrado" con un estado de éxito no se distingue de uno que funciona.
- **Direcciones de correo**: se comprueba lo que se puede, que el dominio exista y tenga servidor de correo, lo que detecta `oscar@gmial.con` pero no una errata antes de la `@`. No hay forma fiable de preguntar si un buzón existe. La consulta va al DNS sobre HTTPS público de Cloudflare, y solo se envía el dominio.
- **Rutas de archivo**: tienen que ser rutas completas de este equipo; las comillas y `file://` valen. Las carpetas compartidas de red (`\\host\share`) se rechazan sin tocarlas: preguntarle a Windows por una inicia sesión en esa máquina con tu cuenta, y el texto pegado puede venir de cualquier parte.

Para volver al modo comandos, pulsa la tecla del punto (.).

## Ejecutar como administrador

Al añadir o editar un comando puedes marcar la casilla "Ejecutar como administrador". El comando se lanzará con privilegios elevados (aparecerá el cuadro de UAC al ejecutarlo).

## Copiar los argumentos de un comando

Selecciona un comando en la lista y pulsa `Alt+O` (o usa el botón Copiar Argumentos) para copiar los argumentos de ese comando al portapapeles. Muy útil para comandos que almacenan URLs o cadenas largas que quieres obtener rápidamente.

## Resumen de modos

La aplicación tiene varios modos, cada uno accesible escribiendo un carácter especial en la caja:

| Carácter | Modo | Descripción |
|----------|------|-------------|
| (por defecto) | Comandos | Ejecutar comandos y aplicaciones guardados |
| `>` | Archivos de comandos | Cambiar a otro archivo de comandos |
| `-` | Sustituciones | Copiar fragmentos de texto al portapapeles |
| `?` | Portapapeles | Acceder al historial del portapapeles |
| `,` | Steam | Lanzar juegos de Steam instalados |
| `;` | Steam no instalados | Instalar los juegos de tu cuenta de Steam que no están instalados |
| `)` | Desinstalar juegos de Steam | Desinstalar juegos de Steam instalados, los más grandes primero |
| `@` | Aplicaciones | Lanzar cualquier programa instalado en este equipo |
| `(` | Desinstalar aplicaciones | Desinstalar programas instalados, los más grandes primero, o por nombre, fecha de instalación o editor |
| `<` | Administrador de tareas | Finalizar programas en ejecución, todas sus instancias a la vez, ordenados por memoria, CPU, nombre o instancias |
| `&` | Perfiles de Chrome | Elegir el perfil con el que los comandos abren Chrome |
| `'` | Capturas | Capturar, describir o recortar una ventana o la pantalla completa |
| `[` | Temporizadores | Cuenta atrás de X minutos (una vez o repetitiva), o un cronómetro que suena cada cierto tiempo |
| `]` | Alarmas | Se disparan a una hora del día (formato 24 horas) |
| `#` | Notebrook | Publicar una nota rápida en tu Notebrook |
| `%` | Google Calendar | Los próximos 30 días de tu calendario, y añadir eventos a las 8:00 |
| `+` | Datos en tiempo real | Leer en voz alta precios, tiempo, titulares y temperaturas del ordenador |
| `!` | Estadísticas | Comandos más y menos usados |
| `$` | SSH | Ejecuta comandos en un servidor remoto y lee la salida |
| `:` | Emojis | Buscar un emoji por su descripción y copiarlo |
| `=` | Conversión de unidades | Convertir un número entre unidades, tallas de calzado incluidas |
| `*` | Caja fuerte cifrada | Contraseñas y otros secretos, cifrados tras una contraseña maestra |
| `_` | Variables de sustitución | Las variables `{{nombre}}` que escribes tú, y que usan tanto las sustituciones como los comandos |
| `/` | Rutas | Actúa sobre los archivos del portapapeles: convertir, transcribir, preguntar a Claude, abrir |
| `{` | Entradas de audio | Hace predeterminado un micrófono u otra entrada |
| `}` | Salidas de audio | Hace predeterminado un altavoz o auricular, oyendo cada uno antes |
| `"` | ¿Funciona? | Comprueba si un enlace, una dirección de correo o una ruta de archivo funciona |
| `.` | (cualquier modo) | Volver al modo Comandos |

## Retroalimentación de audio

La aplicación emite sonidos ante distintas acciones:

- Sonido de arranque al iniciar la aplicación
- Sonidos de mostrar/ocultar al alternar la ventana
- Sonido de coincidencia cuando se encuentra un acceso abreviado exacto
- Sonido al escribir cuando cambian los resultados de búsqueda
- Sonido de pregunta cuando un comando o una sustitución empieza a pedir un parámetro, junto con el "Parámetro de consulta 1" hablado
- Sonido de escritura de consulta en cada pulsación mientras respondes, en lugar de los sonidos de coincidencia y de escritura: el campo de entrada está recogiendo una respuesta, no buscando
- Sonido al ejecutar un comando o lanzar un juego
- Sonido al copiar una sustitución o un elemento del portapapeles

Los sonidos se pueden desactivar desde el diálogo de Ajustes o lanzando la aplicación con `-q`.

## Accesibilidad

La aplicación está pensada con la accesibilidad en mente, en especial para usuarios de lectores de pantalla:

- Todos los cambios de interfaz se anuncian por el lector de pantalla (mediante la biblioteca de voz Prism, que habla con NVDA, JAWS y VoiceOver)
- El primer resultado de búsqueda se lee automáticamente
- Interfaz totalmente manejable por teclado (no hace falta ratón)
- Retroalimentación sonora en todas las interacciones

## Problemas conocidos

La apariencia visual puede no ser la ideal. Soy ciego y no puedo depurar la interfaz.
Alternativa: abre un PR y ayúdame a mejorarla ;)

## TODO

 1. Hacer configurable el atajo global.
 2. Publicar compilaciones firmadas y notarizadas para macOS.
 3. Más idiomas además de inglés y español.

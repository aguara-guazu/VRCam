# VRCam · cámara de fotos para avatares de VRChat

[English](README.md) · **Español** · [日本語](README.ja.md)

Cámara de fotos funcional, con forma de teléfono grande, para llevar en la mano: tiempo de exposición, apertura, ISO, zoom de 16 a 200 mm, autofoco con media pulsación del gatillo o tocando la imagen, profundidad de campo y pantalla táctil con vista en vivo, datos de exposición y revisión de la foto, que se usa con un lápiz en el dedo índice de la otra mano. Se puede soltar para que quede en el aire, como una cámara sobre un trípode, y tiene temporizador. Solo PC.

VRCam tiene dos partes, y una tercera para quien la quiera:

- **La cámara**, que va en el avatar. Es este paquete de Unity.
- **VRCam Companion**, una aplicación de Windows que guarda las fotos como archivos RAW, hace vibrar el control y elige el tamaño del sensor según el visor. Tiene su propio instalador. La cámara también funciona sin ella, con menos funciones (ver «Guardar las fotos»).
- **VRCam para Android**, una aplicación que convierte un celular real en la cámara (ver «Usar un celular real como cámara»).

Todas están en inglés, español y japonés.

## Requisitos

Versiones con las que se verificó; otras pueden funcionar, pero no se probaron:

- Unity 2022.3.22f1 ([versión actual para VRChat](https://creators.vrchat.com/sdk/current-unity-version)).
- VRChat SDK – Avatars 3.10.6.
- VRCFury 1.1533.0. Es obligatorio: suma el animador, el menú y los parámetros al avatar sin tocar sus archivos. Se agrega al proyecto con VRChat Creator Companion ([instrucciones en vrcfury.com](https://vrcfury.com/download), en inglés).
- Para la aplicación: Windows 10 u 11, y VRChat con OSC activado (menú de acción → Options → OSC → Enabled, [OSC Overview](https://docs.vrchat.com/docs/osc-overview)). SteamVR hace falta solo para la vibración, la pestaña del tablero y el tamaño automático del sensor.

## 1. Instalar la aplicación

Ejecute `VRCamCompanion-Setup-<versión>.exe`.

1. **Elija el idioma**: English, Español o 日本語. El instalador sigue en ese idioma y la aplicación se abre en él.
2. Acepte el pedido de permisos de administrador y siga los pasos.

El instalador copia la aplicación a `C:\Program Files\VRCam Companion`, crea su acceso directo en el menú Inicio y agrega dos reglas al cortafuegos de Windows, solo hacia la aplicación y solo desde la red local: `VRCam Companion (mDNS)`, tráfico de entrada por UDP al puerto 5353, para que VRChat pueda encontrar la aplicación en este equipo; y `VRCam Companion (phone)`, tráfico de entrada al puerto 29570, para un celular. Ese puerto está cerrado hasta que usted conecte uno.

El instalador no está firmado, así que Windows muestra el pedido de permisos de administrador con fondo amarillo y puede mostrar una advertencia de SmartScreen. Por ahora es lo esperable.

Para cambiar más adelante el idioma de la aplicación: clic derecho en su icono de la bandeja del sistema → **Idioma (Language)**. El cambio vale en el momento.

## 2. Poner la cámara en el avatar

1. Abra en Unity la escena de su avatar.
2. Abra **Tools → VRCam → Install…**
3. Elija el **Idioma del menú** (English, Español o 日本語) y el **Avatar**. La ventana lista los avatares de las escenas abiertas.
4. Presione **Instalar**. La cámara se agrega al avatar: el teléfono en cada mano (`Anchor-R` y `Anchor-L`) y un lápiz en la punta de cada dedo índice (`Stylus-L` y `Stylus-R`). Se colocan a partir de los huesos del avatar, como punto de partida.
5. Ajuste el agarre: seleccione `Anchor-R` y muévalo o gírelo hasta que el teléfono de muestra (`Preview`) quede bien en la mano derecha. Repita con `Anchor-L` para el modo zurdo, y con `Stylus-L` y `Stylus-R` si algún lápiz no empieza en la punta de su dedo. Las muestras solo existen en el editor; no se suben. **Volver a colocarla en las manos**, en la ventana, devuelve las cuatro partes adonde las pondría el instalador.
6. Suba el avatar como siempre.

No hace falta mover nada a los huesos: al subir el avatar, `Anchor-R` y `Anchor-L` se enlazan solos a las manos, y cada lápiz al último hueso de su dedo índice (a la mano, en un avatar sin huesos de dedos).

La ventana avisa si falta algo: el SDK de VRChat, VRCFury o un avatar en las escenas abiertas.

**Para cambiar más adelante el idioma del menú**, abra de nuevo la ventana, elija otro idioma y presione **Cambiar el idioma del menú**. VRChat guarda el texto del menú cuando se sube el avatar, así que hay que volver a subirlo para ver el cambio.

La cámara lleva su menú en los tres idiomas, en los objetos `Menu-EN`, `Menu-ES` y `Menu-JA`. Solo el elegido llega al avatar que se sube; conviene dejarlos como los deja la ventana.

También se puede instalar a mano, arrastrando `Prefabs/VRCam.prefab` a la raíz del avatar. En ese caso el menú queda en inglés, y las anclas y los dos lugares del lápiz empiezan a los pies del avatar.

La cámara agrega 9 bits de parámetros sincronizados. Sus parámetros empiezan con `VRCam/` y su menú queda en una entrada «VRCam» del menú de expresiones. Cada entrada tiene su icono: blanco para lo que es una cosa y ámbar para la notación de cámara (P, ISO, AF-S, los segundos del temporizador, los megapíxeles).

## 3. Usarla en VRChat

Abra **VRCam Companion** desde el menú Inicio (antes o después que VRChat, da lo mismo), encienda la cámara desde el menú de expresiones y dispare. Las fotos aparecen en `Imágenes\VRCam`.

### Menú de expresiones

| Entrada | Contenido |
| --- | --- |
| Encender | Muestra la cámara y la pone en marcha |
| Disparar | Saca una foto desde el menú, con enfoque previo |
| Zoom | 16 a 200 mm |
| Modo | P, A, S o M |
| Exposición | Velocidad, apertura, ISO, ISO auto, compensación y luz de escena |
| Enfoque | AF-S, AF-C, MF, foco manual, punto central y resalte (*peaking*) |
| Trípode | Dejarla aquí, selfie, temporizador (apagado, 3, 5, 10, 20 o 30 s), agarrar y soltar, agarre libre y celular real (activado mientras un celular real es la cámara; al desactivarlo, la cámara vuelve a la mano) |
| Ajustes | Modo zurdo, silencio, bloquear giro, vista en PC, cámara VRChat, texto en español, tamaño del sensor e interfaz (lo que muestra la pantalla) |

### Gatillo

El gatillo que dispara es el de la mano que sostiene la cámara. Un avatar no recibe los botones del control: recibe el gesto que VRChat arma con cada mano y un número, el «peso» del gesto, que acompaña al gatillo ([parámetros del animador](https://creators.vrchat.com/avatars/animator-parameters/), en inglés). Por eso lo que cuenta es cómo está la mano al apretar ([tabla de gestos de los controles Touch](https://docs.vrchat.com/docs/touch), en inglés):

| Mano de la cámara | Gesto que ve el avatar | Qué hace el gatillo |
| --- | --- | --- |
| Agarre cerrado y pulgar apoyado en el control | *Fist* | Como el botón de una cámara real: a medio recorrido enfoca y, al fondo, dispara. Un apretón rápido hasta el fondo también dispara, apenas termina de enfocar |
| Solo el gatillo: agarre abierto y pulgar apoyado | *Rock N Roll* | Enfoca y dispara. Vale mientras el teléfono está unido a la mano (ver «Sostenerla y soltarla») |
| Agarre cerrado y pulgar levantado | *Hand Gun* con el índice fuera del gatillo, *Thumbs Up* con el índice sobre el gatillo | Apoyar el índice en el gatillo enfoca y dispara |
| Solo el gatillo, con el pulgar levantado | Ninguno en esa tabla | No se puede detectar. Apoye el pulgar, cierre el agarre o use el botón redondo de la pantalla |

Alrededor del botón redondo de la pantalla aparece un arco mientras la cámara lee el gatillo de esa mano: se llena a medida que se aprieta y se pone verde desde el punto en que dispara.

Fuera de *Fist*, la documentación no dice si el peso sigue el recorrido del gatillo o queda fijo (dice que va de 0 a 1 «in various gestures depending on the trigger pull»), así que la cámara acepta los dos casos: si el peso sigue al gatillo, medio recorrido enfoca y el fondo dispara; si queda fijo, el gesto mismo cuenta como un apretón completo. Esto se comprobó en el editor de Unity, no dentro de VRChat.

### Sostenerla y soltarla

Al encender la cámara, el teléfono está en la mano. A partir de ahí se comporta como un objeto que se toma con el **agarre del control**: mientras el agarre está apretado, el teléfono sigue a la mano; al soltarlo, el teléfono queda donde está, flotando, como una cámara sobre un trípode. Para tomarlo de nuevo, acerque la mano al teléfono y cierre el agarre.

- Un avatar no recibe los botones del control, solo el gesto de cada mano ([parámetros del animador](https://creators.vrchat.com/avatars/animator-parameters/), en inglés). El agarre cuenta como apretado en los gestos que cierran los dedos inferiores: *Fist*, *FingerPoint*, *HandGun* y *ThumbsUp* ([controles Touch](https://docs.vrchat.com/docs/touch), [controles Valve Index](https://docs.vrchat.com/docs/valve-index), en inglés).
- Hasta que el agarre se cierra por primera vez, el teléfono sigue unido a la mano: en modo escritorio, o antes de tocar el agarre, no se queda atrás.
- El agarre tiene que estar abierto un quinto de segundo para que el teléfono se suelte, así que un gesto que cambia por un instante no lo suelta.
- Un teléfono suelto no responde al gatillo. Se dispara con el botón redondo de su pantalla, con *Disparar* en el menú o con el temporizador.
- *Trípode → Dejarla aquí* (o la casilla «Trípode» del menú rápido) deja el teléfono fijo en el aire, haga lo que haga el agarre. Al apagarlo, el teléfono vuelve a la mano desde cualquier distancia, en la posición estándar.
- *Trípode → Agarrar y soltar*, apagado, deja el teléfono siempre unido a la mano.
- *Trípode → Agarre libre* (o la casilla «Agarre libre»), encendido de fábrica: un teléfono suelto que se vuelve a tomar queda en la mano tal como estaba, en el lugar y con el ángulo que tenía, aunque esté torcido. Vuelve a la posición estándar al apagar el trípode, al apagar esta opción o al apagar y encender la cámara. Con la opción apagada, el teléfono salta a la posición estándar cada vez que se toma.

### Temporizador

*Trípode → Temporizador* hace que la cámara espere 3, 5, 10, 20 o 30 segundos antes de disparar; la casilla «Temporizador» del menú rápido hace lo mismo y pasa al tiempo siguiente con cada toque. Mientras está activo, la barra de arriba de la pantalla muestra un reloj y los segundos.

Pida la foto como siempre, con el gatillo, con el botón redondo de la pantalla o con *Disparar* en el menú, y la cámara cuenta: la pantalla muestra los segundos que faltan, una luz en la parte de atrás del teléfono parpadea y suena un tic, una vez por segundo y tres veces por segundo durante los últimos tres segundos. Después enfoca y dispara.

Para detener la cuenta, toque otra vez el botón redondo de la pantalla o apague el temporizador. El tiempo elegido se guarda entre sesiones.

### Fotos verticales

La cámara detecta cómo se sostiene el teléfono. Si se pone de pie, hacia cualquiera de los dos lados, la foto se guarda vertical: 1440 × 2160 en vez de 2160 × 1440, por ejemplo. Si se sostiene cabeza abajo, la foto sale igualmente derecha. Cuenta la posición del teléfono en el momento en que se abre el obturador.

- La pantalla acompaña: cada texto gira para leerse derecho, los datos de exposición pasan al borde de arriba y al de abajo de la imagen tal como se ve, y el nombre y el valor del deslizador pasan a sus costados. Los controles no se mueven: siguen en el extremo libre del teléfono, así que con el teléfono de pie quedan arriba o abajo de la imagen.
- La orientación cambia cuando el teléfono se aparta más de 55° de la que tenía, así que una inclinación pequeña no cambia nada. Con el objetivo hacia el suelo o hacia el cielo (a menos de 25° de la vertical) se mantiene la última.
- El deslizador también acompaña: siempre crece hacia arriba, o hacia la derecha cuando queda horizontal, sin importar qué mano sostiene el teléfono ni hacia qué lado está girado. Igual que la pantalla, mantiene el último lado que leyó mientras el teléfono está entre dos lados o el objetivo apunta al suelo o al cielo.
- La foto que se está revisando gira con el teléfono: se muestra entera y derecha, con una banda a cada lado cuando su forma no es la de la vista.
- La imagen de la ventana de escritorio y la de la cámara de VRChat también se muestran derechas, con una banda a cada lado.
- La orientación se mide contra el mundo, no contra el avatar: cuenta hacia dónde queda el «arriba» de la escena para el propio teléfono. Sentado en un asiento inclinado, acostado o con el teléfono dejado en el aire, la foto, la pantalla y el deslizador siguen al teléfono y no al cuerpo.
- La casilla **Bloquear giro** de la segunda página del menú rápido (o *Ajustes → Bloquear giro*) deja la orientación como está: la foto, la pantalla y el deslizador dejan de seguir al teléfono hasta que se desactiva, y un candado en la barra de arriba lo recuerda. Sirve para una toma inclinada a propósito. Se conserva entre sesiones.
- La foto la gira VRCam Companion **0.2.0 o posterior**. Una versión anterior de la aplicación la guarda acostada, como antes.

### Pantalla

Todo el frente del teléfono es la pantalla. Se usa con el lápiz: un puntero corto en el dedo índice de la mano que no sostiene la cámara (la izquierda o, en modo zurdo, la derecha). Solo la punta del lápiz presiona los controles, así que los dedos que sostienen el teléfono, o el gatillo, no cambian nada.

Los controles están en el extremo libre del teléfono, lejos de la mano:

| Control | Qué hace |
| --- | --- |
| VISTA | Pasa a la vista siguiente: detallada (con la que empieza la cámara), imagen limpia, nada y estándar (ver «Qué muestra la pantalla»). El dibujo del botón indica cuánto se muestra. Sin nada a la vista, un anillo tenue marca dónde tocar para volver |
| MENÚ | Abre y cierra el menú rápido: tres páginas de quince casillas sobre la imagen |
| MODO | Muestra la letra del modo de exposición y pasa al siguiente: P, A, S, M |
| SELFIE | Da vuelta la cámara para que mire hacia afuera de la pantalla, a quien sostiene el teléfono, y la devuelve (ver «Selfie») |
| Botón redondo | Saca una foto, con enfoque previo |
| Deslizador | Mueve un valor mientras el lápiz está sobre él: el zoom, hasta que se elija otro. Arriba dice qué mueve y abajo, el valor. Mientras se toca, su perilla se enciende |
| La imagen | Tocarla hace que la cámara siga lo que hay ahí; tocarla otra vez lo termina (ver «Enfoque») |

#### Qué muestra la pantalla

- **Vista estándar:** en la barra de arriba, el modo de exposición, el modo de enfoque (con un punto verde cuando el foco está fijado), `SIGUE` mientras la cámara sigue algo, el temporizador si está activo, `RAW` mientras la aplicación está conectada, un candado con el giro bloqueado, un busto en modo selfie, la distancia de enfoque y la distancia focal. En la barra de abajo, la velocidad, la apertura, el ISO y la escala de exposición con la compensación. Sobre la imagen, el marco de enfoque.
- **Vista detallada,** con la que empieza la cámara: además, los megapíxeles del sensor, la luz de escena en EV, la cuadrícula de tercios, una línea de nivel que se pone verde cuando el teléfono está derecho y el histograma.
- **Imagen limpia:** la imagen sin datos. Los controles siguen ahí y el marco de enfoque aparece solo mientras se enfoca o se sigue algo.
- **Nada:** la imagen sola. Los controles no responden hasta volver con el anillo.

Mientras dura una exposición larga, la pantalla dice «Exponiendo» y muestra una barra con el avance. La vista elegida se guarda entre sesiones.

#### Enfoque

Por defecto la cámara enfoca sola, todo el tiempo, lo que ocupa **el medio de la imagen**: de las distancias que lee en esa zona, toma aquella en la que coincide la mayor parte, y una lectura cuenta más cuanto más cerca del centro está. Un sujeto en el medio le gana al fondo que lo rodea y a algo pequeño que pase por delante. El marco grande sobre la imagen muestra esa zona: blanco en reposo, ámbar mientras enfoca y verde cuando el foco queda fijado.

- **AF-S** (por defecto): en reposo la cámara sigue enfocando; con el gatillo a medio recorrido enfoca una vez y mantiene ese foco hasta soltarlo. **AF-C:** sigue enfocando también con el gatillo a medio recorrido. **MF:** el foco se ajusta a mano, con el deslizador o el menú.
- *Enfoque → Punto central* (o la casilla «Zona de foco» del menú rápido, que entonces dice *Punto*) mide solo en el centro exacto de la imagen, para un sujeto pequeño entre otros. Se guarda entre sesiones.
- **Seguimiento de foco: toque la imagen** con el lápiz sobre una persona o una cosa y la cámara la sigue. Un marco verde pequeño con un punto se queda sobre ella mientras se mueve y mientras se mueve la cámara, el foco va con ella y en la barra de arriba aparece `SIGUE`. El marco pasa a ámbar si la cámara la pierde de vista.
- **Tocar la imagen otra vez,** en cualquier lugar, termina el seguimiento: la cámara vuelve a enfocar el medio de la imagen. También lo terminan cambiar el modo de foco o la zona de foco, dar vuelta la cámara para una selfie y apagar la cámara.
- Cada toque enfoca en el momento, y el pitido suena cuando el foco está ahí.
- Entre un toque y el siguiente hay que levantar la punta del vidrio. El toque no responde con el menú rápido abierto, en foco manual (MF) ni con la vista «nada».
- La cámara distingue lo que sigue de lo que lo rodea por su distancia, así que funciona mejor con algo separado de lo que tiene detrás. Algo que cruza la imagen muy rápido, o que pasa por detrás de otra cosa, se puede perder: toque la imagen dos veces para elegirlo de nuevo.

#### Menú rápido

El menú rápido tiene tres páginas en las mismas casillas. La última casilla de cada una pasa a la siguiente («Más ›») o vuelve a la primera («‹ Volver»), con tres puntos que indican en qué página se está, y MENÚ lo cierra desde cualquiera. Las casillas encendidas se ven en ámbar. Cada casilla tiene su icono y, debajo, su nombre; las que guardan un valor lo muestran entre los dos.

- **Página de la cámara:** modo de foco (AF-S, AF-C, MF), zona de foco (centro o punto), resalte (*peaking*), ISO auto, temporizador, selfie, cuadrícula y siete casillas que muestran un valor y eligen qué mueve el deslizador: zoom, velocidad, apertura, ISO, exposición (la compensación), enfoque (el foco manual) y luz de escena.
- **Página del teléfono:** trípode, agarrar y soltar, agarre libre, bloquear giro, mano izquierda, silencio, tamaño del sensor (cada toque pasa al siguiente; «Auto» indica que es automático), modo de exposición (cada toque pasa al siguiente: P, A, S, M), vista en PC y cámara VRChat.
- **Página de la pantalla:** datos de exposición, marco de foco, deslizador, botón de disparo, botón de modo, menú rápido, panel táctil, idioma y «Apagar», que apaga la cámara.

**Idioma de la pantalla.** La casilla «Idioma» (o *Ajustes → Texto en español*) cambia los textos de la pantalla entre inglés y español. Empieza en el idioma del menú que se eligió al instalar; con el menú en japonés, la pantalla queda en inglés, porque no tiene textos en japonés. Se guarda entre sesiones.

Lo que se elige se guarda entre sesiones. Dos casillas de la tercera página, «Menú rápido» y «Panel táctil», apagan aquello de lo que forman parte: después, solo el menú de expresiones (*Ajustes → Interfaz*) vuelve a encenderlos. Lo mismo ocurre con «Apagar»: la cámara se enciende de nuevo con *Encender*.

#### Los dedos atraviesan el teléfono

En VRChat nada frena la mano, así que la pantalla no espera un toque «sobre el vidrio»:

- Un toque cuenta solo si la punta del lápiz **llega desde el frente** del vidrio. Un dedo que entra por detrás del teléfono, por un costado o desde adentro no presiona nada; tampoco el índice de la otra mano si sostiene el teléfono por detrás, aunque asome un poco por el vidrio.
- Cada botón y cada casilla responde desde 2 mm antes del vidrio hasta 6 cm por detrás, así que un toque rápido o profundo también cuenta, y cuenta **una sola vez**.
- Entre un toque y el siguiente basta con sacar la punta del vidrio hacia el frente, así que varios toques seguidos cuentan todos.
- Si el lápiz atraviesa el teléfono y sale por atrás, o sale de un control de costado por dentro del teléfono, no vuelve a presionar hasta que la punta esté de nuevo al menos 1 cm delante del vidrio.
- Con la punta apoyada sobre el vidrio se puede deslizar hasta un control, como en un teléfono.
- En el deslizador, el valor casi no cambia con la profundidad de la punta (menos de 0,5 mm de recorrido en los primeros 15 mm).

Límite conocido: un dedo que atraviesa el teléfono desde atrás y sale más de 1 cm por el frente cuenta, al volver, como un toque desde el frente.

*Ajustes → Interfaz* enciende o apaga cada parte: el panel táctil con su lápiz, el deslizador, el disparador en pantalla, el botón de modo, el menú rápido, los datos de exposición, el marco de enfoque y la cuadrícula.

En modo zurdo el teléfono se sostiene girado media vuelta y la pantalla gira con él, así que los controles siguen en el extremo libre.

Todo lo que cambia el menú de expresiones se puede cambiar también desde la pantalla, y al revés; lo único que la pantalla no puede hacer es encender la cámara.

### «Luz de la escena»

Los mundos de VRChat no tienen una luminancia física: un valor de píxel no dice cuántos lux hay. Este control indica a la cámara a qué exposición real equivale el mundo (de día soleado a interior de noche), para que tiempo, apertura e ISO den valores creíbles.

### Selfie

El botón **SELFIE** de la pantalla (o la casilla «Selfie» del menú rápido, o *Trípode → Selfie* en el menú de expresiones) da vuelta la cámara: mira hacia afuera de la pantalla, a quien sostiene el teléfono, como la cámara frontal de un teléfono.

- La pantalla muestra la imagen como un espejo, así que moverse hacia un lado es moverse hacia ese lado de la pantalla. La foto se guarda como la ve la cámara, sin espejar.
- Todo lo demás funciona igual: zoom, exposición, enfoque, seguimiento de foco, fotos verticales y exposiciones largas.
- No se guarda entre sesiones: la cámara siempre empieza mirando por el objetivo.

### Qué se guarda entre sesiones

VRChat conserva los parámetros de un avatar marcados como guardados ([Expressions Menu and Controls](https://creators.vrchat.com/avatars/expression-menu-and-controls/)), y la cámara marca así todo lo que se ajusta: zoom, modo y valores de exposición, modo y zona de foco, temporizador, tamaño del sensor, la vista de la pantalla y cada opción de la pantalla, del teléfono y del menú. Lo que es del momento no se guarda: si la cámara está encendida, el teléfono dejado en el aire, la selfie, el seguimiento de foco y el menú rápido abierto.

### Exposiciones largas

Con el obturador abierto más tiempo que un cuadro del juego, la cámara suma los cuadros que el juego dibuja mientras tanto. El juego no dibuja lo que ocurre entre un cuadro y el siguiente, así que, sumados tal cual, lo que se mueve aparecería como una copia nítida por cuadro. La cámara extiende cada cuadro a lo largo del camino que recorrió cada cosa desde el cuadro anterior, de modo que los cuadros se continúan uno con otro y lo que se mueve deja una sola estela continua, como con un obturador real:

- **Se mueve la cámara.** La cámara sabe dónde estaba en el cuadro anterior y a qué distancia está cada punto de la imagen, así que la estela de todo lo que está quieto en el mundo es exacta.
- **Algo se mueve por su cuenta** (un avatar, un vehículo). La cámara lo busca en el cuadro anterior, en una copia pequeña de la imagen con su profundidad, y lo extiende a lo largo del camino que recorrió. Lo que está delante de él queda delante.

Límites:

- El camino entre dos cuadros se toma como una línea recta.
- Lo que se mueve más de un octavo del ancho de la imagen en un cuadro, o cambia mucho de aspecto de un cuadro al siguiente (algo que gira, una luz que parpadea), no se encuentra y se suma como lo dibujó el juego. Lo mismo ocurre con lo que se mueve menos de una tricentésima parte del ancho en un cuadro: sus copias quedan así de juntas.
- Lo que un objeto en movimiento tapaba al empezar el cuadro, y la parte de ese objeto que algo de adelante tapa, salen de la copia pequeña del cuadro anterior, así que tienen menos nitidez.
- La cámara reconoce lo que se mueve, y lo distingue de lo que tiene detrás, por la distancia. Lo que se mueve a menos de una décima parte de esa distancia de una pared o del piso no se sigue, y donde sí se sigue puede arrastrar consigo parte de la pared o del piso. Lo que cambia sin moverse (una pantalla, una luz que se enciende o se apaga) tampoco se sigue.
- Donde dos cosas a distancias distintas se mueven sobre el mismo lugar, la estela es la de la más cercana.
- Lo transparente, que no tiene profundidad, no se sigue.
- En P y A la cámara dibuja la escena al tamaño del sensor durante poco más de un segundo desde el disparo. Si resuelve una exposición más larga, la foto sale igual de luminosa, pero lo que se mueve deja solo la estela de ese primer segundo. En S y M cuenta todo el tiempo.

Esto se midió en el editor de Unity, con una caja que cruza la imagen y con una cámara que gira; todavía no se probó dentro de VRChat con avatares.

### Tamaño del sensor

*Ajustes → Sensor* elige la resolución de las fotos. Todos los tamaños son de proporción 3:2:

| Entrada | Megapíxeles | Comentario |
| --- | --- | --- |
| Automático | | Por defecto. Vale el tamaño que propone la aplicación según el visor; sin ella, 1620 × 1080 |
| 1620 × 1080 | 1,7 | El más liviano |
| 2160 × 1440 | 3,1 | |
| 2700 × 1800 | 4,9 | |
| 3240 × 2160 | 7,0 | |
| 3840 × 2560 | 9,8 | El más pesado |

En *Automático*, la aplicación le pregunta a SteamVR con cuántos píxeles dibuja cada ojo y propone el tamaño con la cantidad de píxeles más parecida, para que la foto tenga el mismo nivel de detalle que lo que se ve en el visor. En modo escritorio, o sin la aplicación, queda 1620 × 1080.

Ese tamaño es el de las fotos. La pantalla, la vista de escritorio y la cámara de VRChat muestran la imagen en vivo a 1080 × 720 con cualquiera de ellos; la cámara dibuja la escena al tamaño del sensor solo mientras toma una foto.

La elección se guarda entre sesiones y no se sincroniza: los demás jugadores no la ven.

Al cambiar de tamaño se pierde la foto que la cámara tenía retenida: conviene esperar a que la aplicación la guarde.

## Guardar las fotos

Hay tres niveles:

1. **Con VRCam Companion**: guarda cada foto como DNG de 16 bits con profundidad y datos de exposición en `Imágenes\VRCam\raws` (o en la carpeta que se elija desde la aplicación) y la foto revelada en `Imágenes\VRCam\pictures`, agrega la vibración del control y elige el tamaño del sensor según el visor. Queda abierta en la bandeja de Windows y se ve también como pestaña en el tablero de SteamVR. Es el modo completo.
2. **Sin la aplicación**: active «Ajustes → Cámara VRChat». La cámara de VRChat muestra la imagen ya revelada y se guarda con su disparador normal, como PNG de 8 bits.
3. **Solo mirar**: la pantalla muestra la última foto.

Para los niveles 1 (ruta de foto) y 2, la cámara tiene que estar a menos de unos 60 cm del encuadre de la cámara de VRChat; más lejos, esa cámara deja de dibujarla.

### La aplicación

- La ventana muestra tres indicadores (VRChat, Cámara, SteamVR), la última foto y los botones *Carpeta de fotos*, *Abrir última foto*, *Leer foto retenida* y *Probar vibración*.
- **Carpeta de los RAW**: *Cambiar…* lleva los RAW a otra carpeta, por ejemplo en otro disco. Vale desde la foto siguiente.
- Cerrar la ventana no cierra la aplicación: queda en la bandeja del sistema y sigue guardando fotos. *Salir* está en el menú del icono de la bandeja.
- **Iniciar con Windows**: casilla de la ventana. Viene desactivada.
- **Celular**: *Conectar celular…* muestra el código que un celular lee para conectarse. *Olvidar* les cierra la entrada a los que se habían conectado.
- Con SteamVR abierto, la misma interfaz aparece como pestaña **VRCam** del tablero.

### Si algo no funciona

El registro, en la parte de abajo de la ventana, dice el motivo. Los casos más comunes:

| Síntoma | Qué probar |
| --- | --- |
| *VRChat* dice «sin mensajes OSC todavía» | OSC está desactivado en VRChat, o todavía no cambió ningún parámetro: encienda la cámara desde el menú |
| *VRChat* dice «puerto OSC 9001 ocupado» | Otro programa usa ese puerto y VRChat no encontró la aplicación. Revise que exista la regla `VRCam Companion (mDNS)` en el cortafuegos de Windows, o cierre el otro programa. La aplicación reintenta sola |
| No vibra | Botón *Probar vibración*, con SteamVR abierto |
| No guarda fotos | Botón *Leer foto retenida* después de un disparo. Si falla, el registro dice por qué |
| El sensor no cambia con el visor | *Ajustes → Sensor* tiene que estar en *Automático*, y SteamVR, abierto |
| Cerré la ventana y la aplicación sigue abierta | Es lo previsto: queda en la bandeja. *Salir* está en el menú del icono |
| La aplicación está en otro idioma | Clic derecho en el icono de la bandeja → *Idioma (Language)* |
| El menú de la cámara está en otro idioma | Repita el paso 2 con el idioma que quiera y vuelva a subir el avatar |

El archivo de configuración de la aplicación se abre desde el icono de la bandeja: clic derecho → *Abrir configuración*. Cada ajuste viene con un comentario que lo explica.

## Usar un celular real como cámara

Con la aplicación VRCam para Android, su celular ocupa el lugar de la cámara: donde está el celular en su habitación, está la cámara en el mundo. Su pantalla muestra lo que ve la cámara, y desde ella se cambian los ajustes, se enfoca tocando la imagen y se dispara.

Hace falta Android 10 o posterior, VRCam Companion en la computadora, y el celular en la misma red que la computadora. El avatar tiene que estar subido con esta versión de la cámara o una posterior.

1. **Conéctelo.** En VRCam Companion, presione *Conectar celular…* y lea el código con la aplicación. Una sola vez.
2. **Deje que reconozca la habitación.** Dé un paso hacia un lado y una vuelta completa, despacio, como si filmara la habitación: unos treinta segundos. Si no puede dar toda la vuelta, *Terminar así* guarda lo que vio, pero el celular sabrá con menos precisión dónde está. Lo que ya reconoce se cubre con una malla de triángulos: apunte a lo que todavía no la tiene. Solo la primera vez en cada habitación. Las imágenes de su cámara nunca salen del celular.
3. **Ubíquelo en el juego.** Sostenga el celular y un control bien juntos y muévalos durante cinco segundos, inclinándolos y girándolos, con el visor despierto. Al día siguiente el celular reconoce la habitación y este paso no hace falta. Si la cámara no está donde está el celular, por ejemplo después de volver a configurar el visor, repítalo desde los ajustes de la aplicación.
4. Abra VRChat con el avatar y encienda la cámara, desde la aplicación o desde el menú.

Después de ubicarlo, la aplicación ofrece aprender dónde está el código del monitor. Si acepta, cuando el celular tenga que reconocer la habitación otra vez desde cero bastará con mirar ese código desde algunos lugares para ubicarlo, sin control, mientras el monitor siga donde está. Si lo que cambió es la configuración del visor, hace falta el control.

Conviene saber:

- **No minimice la ventana de VRChat.** La imagen sale de ahí. Puede estar detrás de otras ventanas. Mientras tanto, esa ventana muestra lo que ve la cámara; el visor muestra el juego como siempre.
- En el visor, la cámara está donde está su celular, así que puede encontrarla con la mano.
- Puede sostenerlo de pie o acostado, desde que lee el código: todo se acomoda a cómo lo sostiene, aunque el giro automático de Android esté apagado, y una foto tomada de pie se guarda vertical.
- **Sin visor**, o sin ubicarlo, la cámara empieza frente al avatar y desde ahí sigue los movimientos del celular. La palanca de la pantalla la lleva más lejos.
- El celular sabe dónde está mirando la habitación. Con poca luz, frente a una pared lisa o con su cámara tapada pierde su lugar después de dos o tres segundos, y lo recupera en cuanto ve algo que conoce.
- *Trípode → Celular real*, en el menú, le devuelve la cámara a su mano en cualquier momento.
- El Wi-Fi decide con cuánto retraso llega la imagen. La aplicación muestra el retraso en sus ajustes.

Si el celular no encuentra la computadora: ambos tienen que estar en la misma red, y esa red tiene que dejar que sus equipos se comuniquen entre sí, cosa que muchas redes de invitados no hacen. Revise también que la regla `VRCam Companion (phone)` esté en el cortafuegos de Windows.

## Qué ven los demás

Los demás jugadores ven el teléfono, su pantalla en espera y el lápiz, y oyen el obturador (salvo en modo silencio). Cuando el teléfono se suelta, lo ven quedarse en el aire. Cuando se vuelve a tomar tal como estaba, el cliente de cada jugador calcula ese agarre con lo que ve en ese momento, así que puede no coincidir del todo con lo que ve quien lo sostiene (no se comprobó dentro de VRChat). Durante el temporizador ven parpadear la luz y oyen el tic una vez por segundo. Las cámaras, las texturas de proceso, la pantalla en vivo y los controles táctiles solo existen para quien la usa. Mientras un celular real es la cámara, los demás la ven en su mano y no donde está el celular.

## Impacto en el rendimiento

Medido con la calculadora del SDK 3.10.6 sobre un avatar de prueba; son los valores que la cámara suma a los del avatar:

| Categoría | Suma | Límite «Excellent» en PC |
| --- | --- | --- |
| Polígonos | 1059 | 32 000 |
| Mallas | 3 | 4 |
| Ranuras de material | 4 | 4 |
| Fuentes de audio | 1 | 1 |
| Restricciones (*constraints*) | 6 | 100 |
| Contactos | 0: los 34 de la pantalla táctil, del agarre y del nivel son solo locales y la calculadora no los cuenta ([contactos](https://creators.vrchat.com/avatars/avatar-dynamics/contacts/), en inglés) | 8 |
| Memoria de texturas | 4,8 MB (las texturas de proceso no se cuentan) | 40 MB |

Cada valor está dentro del límite «Excellent», pero el rango es el del avatar con la cámara: las cuatro ranuras de material lo dejan, como mucho, en «Good» (límite 8), y para que las mallas y las fuentes de audio sigan en «Excellent» el avatar puede tener una sola malla y ninguna fuente de audio propia. Los límites de cada rango están en la [tabla oficial](https://creators.vrchat.com/avatars/avatar-performance-ranking-system/). El conteo de texturas es el de la calculadora del editor; el juego podría contarlas distinto.

El costo real para quien la usa es de GPU. Con la cámara encendida se dibuja la escena dos veces más (color y profundidad) a 1080 × 720, para la pantalla, sea cual sea el tamaño del sensor. Al tamaño del sensor se dibuja solo mientras se toma una foto: desde que el gatillo llega al fondo y durante el tiempo que puede durar la exposición, que es un cuarto de segundo como mínimo en S y M y poco más de un segundo en P y A. Del tamaño del sensor dependen el peso de cada disparo y la memoria de video:

| Sensor | Memoria de video antes de la primera foto | Desde la primera foto |
| --- | --- | --- |
| 1620 × 1080 | unos 57 MB | unos 132 MB |
| 2160 × 1440 | unos 67 MB | unos 200 MB |
| 2700 × 1800 | unos 81 MB | unos 288 MB |
| 3240 × 2160 | unos 97 MB | unos 395 MB |
| 3840 × 2560 | unos 119 MB | unos 537 MB |

La memoria es la que el editor de Unity contabiliza para las texturas de proceso del tamaño activo (Direct3D 11); no se midió en el juego. Las texturas de la toma se crean con la primera foto y quedan desde entonces. Quien tenga una tarjeta gráfica con poca memoria puede fijar un tamaño menor en el menú.

Los textos de la pantalla están dibujados con la tipografía Aileron, publicada con licencia CC0 1.0 ([dotcolon.net/font/aileron](https://dotcolon.net/font/aileron)). El paquete incluye solo la textura ya dibujada, no el archivo de la tipografía.

Los iconos de la pantalla y del menú de expresiones son una sola familia. La mayoría proviene de [Lucide](https://lucide.dev) (licencia ISC; algunos de sus iconos derivan de Feather, con licencia MIT). El trípode, el bloqueo de giro, la compensación de exposición y las vistas de la pantalla están dibujados con el mismo estilo, y la notación de cámara está compuesta en Aileron. La licencia de Lucide está en `Icons/LUCIDE-LICENSE.txt`.

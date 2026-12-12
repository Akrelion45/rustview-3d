# RustView

Ein kompakter 3D-Viewer für FBX, GLB und glTF 2.0. RustView lädt Modelle lokal, zeigt die Geometrie und Materialien an und spielt eingebettete Animationen ab. Die Oberfläche ist auf Deutsch.

![RustView mit dem animierten Testmodell Flex](docs/RustView.png)

## Schnellstart

Unter Windows öffnet ein Doppelklick auf **RustView.exe** das erste Modell im Programmordner. Ist dort keines, sucht RustView im Arbeitsordner. Über **Öffnen** oder per Drag-and-drop lässt sich jederzeit eine Datei auswählen. Wenn ein Ordner geöffnet wird, erscheinen seine Modelle alphabetisch in der Dateiliste.

Ein animiertes Modell startet mit dem ersten Clip. Wähle rechts eine andere Animation aus oder ziehe den Abspielkopf an die gewünschte Stelle. Über die Figur neben **Animationen** gelangst du zur Ruhepose. Bei statischen Modellen schaltet die Leertaste die automatische Drehung ein und aus.

Zum Ausprobieren liegen zwei Versionen desselben animierten Modells in [tests/fixtures](tests/fixtures). Ziehe **Flex.fbx** oder **Flex.glb** auf das Fenster. Mit **Bild ↑** und **Bild ↓** kannst du zwischen den Formaten wechseln.

## Modell untersuchen

- **Modell** zeigt Abmessungen in Metern, Geometrie, Knochen, Materialien und Animationen. Die Maße beziehen sich auf die Ruhepose.
- **Szene** zeigt bei mehrteiligen Modellen und Skeletten die Meshes und die Hierarchie. Einzelne Teile lassen sich ausblenden oder fokussieren.
- **Materialien** zeigt Texturen mit Auflösung und Kanalzuordnung. Fehlende Bilder meldet der Viewer über das Warnsymbol in der Statusleiste.
- **Ansicht** bietet Material-, Ton-, Basisfarben- und Normalendarstellung sowie Drahtgitter und Skelett. Der Export speichert ein PNG oder die Modellanalyse als JSON.

Bei FBX zählt RustView die Kontrollpunkte, bei glTF die Positionswerte der dargestellten Mesh-Primitiven. Trennungen an Material- oder UV-Grenzen können die Vertexzahl erhöhen. Die Dreieckszahl bezieht sich auf die triangulierte Geometrie. Instanzen werden pro sichtbarem Szenenknoten gezählt.

## Steuerung

| Eingabe | Funktion |
| --- | --- |
| Linke Maustaste ziehen | Drehen |
| Rechte oder mittlere Maustaste ziehen | Verschieben |
| Mausrad · Doppelklick | Zum Mauszeiger zoomen · Drehpunkt auf Oberfläche setzen |
| F · R | Einpassen · Ansicht zurücksetzen |
| 1 · 3 · 7 | Vorne · rechts · oben |
| O · T | Projektion wechseln · automatisch drehen |
| G · W · B | Raster · Drahtgitter · Knochen |
| Leertaste · L | Wiedergabe oder Pause · Schleife |
| ↑ / ↓ · ← / → | Clip wechseln · ein Bild zurück oder vor |
| Pos1 · Ende | Anfang · Ende des Clips |
| Strg+O · Strg+Umschalt+O | Datei · Ordner öffnen |
| Bild ↑ / Bild ↓ · F5 | Datei wechseln · neu laden |
| Strg+S · Strg+Umschalt+S | PNG · JSON speichern |
| Tab · F11 · F1 | Seitenleiste · Modellansicht · Hilfe |

## Aus dem Quellcode starten

Benötigt werden Rust 1.90 oder neuer, ein C-Compiler für ufbx und für die 3D-Ansicht eine Grafikumgebung mit OpenGL 3.3. Für Windows x64 eignet sich die MSVC-Toolchain mit den Visual Studio C++ Build Tools und einem Windows SDK. Blender wird zum Ausführen und Testen nicht benötigt.

```powershell
cargo build --release --locked
.\target\release\rustview.exe .\tests\fixtures\Flex.glb
```

### Portables Windows-Paket

Für den portablen x64-Build wird zusätzlich Python 3.9 oder neuer mit der Standardbibliothek benötigt. Schließe eine laufende Kopie von RustView im Projektordner, bevor du den Paketbau startest.

```powershell
python .\scripts\package_windows.py
```

Das Skript erzeugt **RustView.exe** und **RustView-Windows-x64.zip** im Projektordner. Die EXE enthält die C-Laufzeit. Das ZIP enthält außerdem diese Anleitung, die Flex-Beispiele und Lizenzhinweise. Beim Packen werden nur fest aufgeführte Dateien übernommen.

## Kommandozeile

Die Analyse funktioniert auch ohne Grafikfenster. Unter Windows wartet PowerShell mit `| Out-Null` auf den Abschluss der GUI-Anwendung.

```powershell
$viewer = ".\target\release\rustview.exe"
& $viewer --scan .\tests\fixtures\Flex.fbx .\target\Flex.json | Out-Null
& $viewer --scan .\tests\fixtures .\target\Ordner.scan.json | Out-Null
& $viewer .\tests\fixtures\Flex.glb --clip Biegen --time 0.5 --only-model --screenshot .\target\Flex.png | Out-Null
```

Der Ordnerscan prüft alle unterstützten Dateien direkt im gewählten Ordner. Der Bericht enthält eine Zusammenfassung und die Ergebnisse je Datei. Fehlerhafte Dateien erhalten einen eigenen Fehlereintrag. Die übrigen werden weiter geprüft. Der Prozess endet mit Code 1, wenn mindestens eine Datei nicht geöffnet werden konnte. Hinweise auf fehlende Texturen zählen als Warnungen. Alle Indizes in den JSON-Verweisen auf Meshes, Materialien und Bilder beginnen bei 0.

`--clip` akzeptiert den genauen Namen, einen Index ab 0 oder `rest` für die Ruhepose. `--time` wird in Sekunden angegeben. Für Bilder stehen `--front`, `--zoom 1.5`, `--focus Meshname`, `--bones`, `--wire` und `--size 1280x800` zur Verfügung. Die Fenstergröße hängt von Bildschirm und Skalierung ab. Ein Screenshot benötigt eine grafische Sitzung.

## Tests

```powershell
cargo fmt --check
cargo clippy --locked --release --all-features --all-targets -- -D warnings
cargo test --locked --release
```

Unter [tests/fixtures](tests/fixtures) liegt das eigene Testmodell **Flex** als FBX und GLB mit sechs Knochen und zwei Clips. Die Tests vergleichen für beide Formate zehn Posen mit den in Blender gemessenen Geometriegrenzen.

Für die Varianten mit Draco und Meshopt wurden die Grenzen nach dem erneuten Import der komprimierten Dateien in Blender gemessen. Die Toleranz beträgt für jede der 50 Posen 0,01 mm.

Ein optionaler Test bedient die Anwendung im eigenen Fenster und schreibt Kontrollbilder nach `target/`.

```powershell
$env:RUSTVIEW_SMOKE = "1"
try {
    cargo run --release --locked --features ui-smoke -- tests/fixtures/Flex.fbx
} finally {
    Remove-Item Env:\RUSTVIEW_SMOKE
}
```

## Hinweise

Die glTF-Unterstützung umfasst Draco, Meshopt (EXT und KHR), quantisierte Meshes, Morph-Targets und WebP-Texturen. RustView zeigt bei mehreren glTF-Szenen die Standardszene und wertet die ersten beiden UV-Sets aus. Externe Texturen und Binärdaten müssen lokal vorliegen. Dateien mit zwingend erforderlichen BasisU-/KTX2-Texturen werden derzeit nicht unterstützt.

Die Studiobeleuchtung und die Zuordnung nicht standardisierter FBX-Materialeigenschaften können sich vom Quellprogramm unterscheiden. Transparenz in FBX-Farbtexturen wird als Alphamaske ausgewertet.

Zum Einsatz kommen unter anderem [ufbx](https://github.com/ufbx/ufbx), [gltf-rs](https://github.com/gltf-rs/gltf), [egui](https://github.com/emilk/egui) und [Phosphor Icons](https://phosphoricons.com/). RustView und die Flex-Testdateien stehen unter der [MIT-Lizenz](LICENSE).

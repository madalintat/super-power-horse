import QtQuick
import QtQuick.Shapes
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui
import "horse.js" as H

// The horse from the app, drawn in the bar's own colour. It stands at rest,
// gallops in the accent colour while the computer works, and is dimmed when
// the app is not running. A click opens the panel (and starts the app);
// a right click quits it.
BarWidget {
  id: root
  moduleName: "superpowerhorse.horse"
  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  // work, rest or off: written by the app to $XDG_RUNTIME_DIR/super-power-horse.state
  property string horseState: "off"
  // what the machine is doing, in one line: written by the app to $XDG_RUNTIME_DIR/super-power-horse.line
  property string horseLine: ""
  property int frame: 0
  readonly property bool working: horseState === "work"
  readonly property real horseHeight: Math.round((root.bar && root.bar.barSize ? root.bar.barSize : Style.bar.sizeHorizontal) * 0.66)
  readonly property real scaleBy: horseHeight / 234

  // The outlines are in a 419 x 234 box starting at (17, 25); draw them at bar
  // size by scaling the numbers themselves, so no item transform is involved.
  function sized(d) {
    var i = 0
    return d.replace(/-?\d+(?:\.\d+)?/g, function(n) {
      return ((parseFloat(n) - (i++ % 2 ? 25 : 17)) * root.scaleBy).toFixed(2)
    })
  }

  Translations { id: strings; directory: Qt.resolvedUrl("i18n") }

  FileView {
    path: Quickshell.env("XDG_RUNTIME_DIR") + "/super-power-horse.state"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.horseState = text().trim() || "off"
    onLoadFailed: root.horseState = "off"
  }

  FileView {
    path: Quickshell.env("XDG_RUNTIME_DIR") + "/super-power-horse.line"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.horseLine = text().trim()
    onLoadFailed: root.horseLine = ""
  }

  // constant motion, so linear; off when animations are turned off
  Timer {
    running: root.working && Style.duration(85) > 0
    repeat: true
    interval: 85
    onTriggered: root.frame = (root.frame + 1) % H.GALLOP.length
  }

  WidgetButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    text: ""
    hasVisualContent: true
    fixedWidth: Math.round(419 * root.scaleBy) + Style.space(12)
    dimmed: root.horseState === "off"
    tooltipText: root.horseState !== "off" && root.horseLine !== ""
      ? root.horseLine + "\n" + strings.t("tooltip.hint")
      : strings.t("tooltip." + root.horseState)
    onPressed: function(mouseButton) {
      var horse = "\"$(command -v horse || echo $HOME/.local/bin/horse)\""
      if (mouseButton === Qt.LeftButton) root.bar.run(horse + " toggle")
      else if (mouseButton === Qt.RightButton && root.horseState !== "off") root.bar.run(horse + " quit")
    }
  }

  Item {
    anchors.centerIn: button
    width: 419 * root.scaleBy
    height: root.horseHeight
    opacity: root.horseState === "off" ? 0.45 : 1
    clip: true

    Shape {
      anchors.fill: parent
      preferredRendererType: Shape.CurveRenderer
      ShapePath {
        fillColor: root.working ? Commons.Color.accent : (root.bar ? root.bar.barForeground : Commons.Color.foreground)
        fillRule: ShapePath.WindingFill
        strokeColor: "transparent"
        PathSvg { path: root.sized(H.HORSE[root.working ? H.GALLOP[root.frame] : H.STILL]) }
      }
    }
  }
}

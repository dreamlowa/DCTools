"""Иконки для кнопок Qt-интерфейса, нарисованные кодом (без внешних файлов)."""
from __future__ import annotations

from PySide6.QtCore import QPointF, QRectF, Qt
from PySide6.QtGui import (
    QColor,
    QIcon,
    QPainter,
    QPainterPath,
    QPen,
    QPixmap,
)

SIZE = 32


def _pen(painter: QPainter, color: str, width: float = 2.4) -> None:
    pen = QPen(QColor(color))
    pen.setWidthF(width)
    pen.setCapStyle(Qt.PenCapStyle.RoundCap)
    pen.setJoinStyle(Qt.PenJoinStyle.RoundJoin)
    painter.setPen(pen)
    painter.setBrush(Qt.BrushStyle.NoBrush)


def _gear(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawEllipse(QPointF(16, 16), 4.6, 4.6)
    for dx, dy in ((0, -9), (0, 9), (-9, 0), (9, 0),
                   (-6.4, -6.4), (6.4, 6.4), (-6.4, 6.4), (6.4, -6.4)):
        p.drawLine(QPointF(16 + dx * 0.72, 16 + dy * 0.72),
                   QPointF(16 + dx, 16 + dy))


def _search(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawEllipse(QPointF(13.5, 13.5), 6.2, 6.2)
    p.drawLine(QPointF(18.2, 18.2), QPointF(24, 24))


def _printer(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawRect(QRectF(8, 14, 16, 9))
    p.drawRect(QRectF(11, 8, 10, 6))
    p.drawRect(QRectF(11, 20, 10, 6))


def _image(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawRect(QRectF(7, 9, 18, 14))
    p.drawEllipse(QPointF(12.5, 13.5), 1.6, 1.6)
    path = QPainterPath(QPointF(9, 21))
    path.lineTo(15, 15.5)
    path.lineTo(19, 19)
    path.lineTo(22, 16.5)
    path.lineTo(23, 21)
    p.drawPath(path)


def _folder(p: QPainter, c: str) -> None:
    _pen(p, c)
    path = QPainterPath(QPointF(7, 11))
    path.lineTo(13, 11)
    path.lineTo(15, 14)
    path.lineTo(25, 14)
    path.lineTo(25, 23)
    path.lineTo(7, 23)
    path.closeSubpath()
    p.drawPath(path)


def _doc(p: QPainter, c: str) -> None:
    _pen(p, c)
    path = QPainterPath(QPointF(10, 7))
    path.lineTo(19, 7)
    path.lineTo(23, 11)
    path.lineTo(23, 25)
    path.lineTo(10, 25)
    path.closeSubpath()
    p.drawPath(path)
    p.drawLine(QPointF(19, 7), QPointF(19, 11))
    p.drawLine(QPointF(19, 11), QPointF(23, 11))
    for y in (15, 18, 21):
        p.drawLine(QPointF(13, y), QPointF(20, y))


def _check(p: QPainter, c: str) -> None:
    _pen(p, c, 3.0)
    path = QPainterPath(QPointF(8, 17))
    path.lineTo(13.5, 22.5)
    path.lineTo(24, 10)
    p.drawPath(path)


def _bars(p: QPainter, c: str) -> None:
    _pen(p, c)
    for x, h in ((9, 6), (14, 10), (19, 8), (24, 13)):
        p.drawLine(QPointF(x, 24), QPointF(x, 24 - h))


def _reset(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawArc(QRectF(8, 8, 16, 16), 40 * 16, 280 * 16)
    path = QPainterPath(QPointF(21.5, 6.5))
    path.lineTo(24.5, 11)
    path.lineTo(19.5, 12)
    p.drawPath(path)


def _help(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawEllipse(QPointF(16, 16), 9.5, 9.5)
    p.drawArc(QRectF(12.5, 10.5, 7, 7), 20 * 16, 220 * 16)
    p.drawLine(QPointF(16, 17), QPointF(16, 19.5))
    p.drawPoint(QPointF(16, 23))


def _save(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawRect(QRectF(7, 7, 18, 18))
    p.drawRect(QRectF(11, 7, 10, 6))
    p.drawRect(QRectF(11, 17, 10, 8))


def _load(p: QPainter, c: str) -> None:
    _folder(p, c)
    _pen(p, c, 2.0)
    p.drawLine(QPointF(16, 13), QPointF(16, 20))
    p.drawLine(QPointF(13, 17), QPointF(16, 20))
    p.drawLine(QPointF(19, 17), QPointF(16, 20))


def _trash(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawLine(QPointF(8, 11), QPointF(24, 11))
    p.drawLine(QPointF(13, 11), QPointF(13, 8))
    p.drawLine(QPointF(19, 11), QPointF(19, 8))
    p.drawLine(QPointF(13, 8), QPointF(19, 8))
    p.drawRect(QRectF(10, 11, 12, 14))
    for x in (14, 18):
        p.drawLine(QPointF(x, 14), QPointF(x, 22))


def _files(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawRect(QRectF(8, 10, 11, 14))
    p.drawRect(QRectF(13, 7, 11, 14))


def _arrow_down(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawLine(QPointF(16, 8), QPointF(16, 21))
    p.drawLine(QPointF(11, 16), QPointF(16, 21))
    p.drawLine(QPointF(21, 16), QPointF(16, 21))
    p.drawLine(QPointF(9, 25), QPointF(23, 25))


def _sun(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawEllipse(QPointF(16, 16), 5.2, 5.2)
    for dx, dy in ((0, -9.5), (0, 9.5), (-9.5, 0), (9.5, 0),
                   (-6.7, -6.7), (6.7, 6.7), (-6.7, 6.7), (6.7, -6.7)):
        p.drawLine(QPointF(16 + dx * 0.75, 16 + dy * 0.75),
                   QPointF(16 + dx, 16 + dy))


def _moon(p: QPainter, c: str) -> None:
    _pen(p, c)
    path = QPainterPath()
    path.addEllipse(QRectF(7, 7, 18, 18))
    cut = QPainterPath()
    cut.addEllipse(QRectF(13, 4, 18, 18))
    p.drawPath(path.subtracted(cut))


def _play(p: QPainter, c: str) -> None:
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(QColor(c))
    path = QPainterPath(QPointF(12, 8))
    path.lineTo(24, 16)
    path.lineTo(12, 24)
    path.closeSubpath()
    p.drawPath(path)


def _stop(p: QPainter, c: str) -> None:
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(QColor(c))
    p.drawRoundedRect(QRectF(10, 10, 12, 12), 2.5, 2.5)


def _table(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawRect(QRectF(7, 9, 18, 14))
    for y in (13.5, 18.5):
        p.drawLine(QPointF(7, y), QPointF(25, y))
    for x in (12.5, 18.5):
        p.drawLine(QPointF(x, 9), QPointF(x, 23))


def _plug(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawRect(QRectF(11, 14, 10, 8))
    p.drawLine(QPointF(13.5, 14), QPointF(13.5, 9))
    p.drawLine(QPointF(18.5, 14), QPointF(18.5, 9))
    p.drawLine(QPointF(16, 22), QPointF(16, 25))


def _cross(p: QPainter, c: str) -> None:
    _pen(p, c, 2.8)
    p.drawLine(QPointF(10, 10), QPointF(22, 22))
    p.drawLine(QPointF(22, 10), QPointF(10, 22))


def _upload(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.drawLine(QPointF(16, 22), QPointF(16, 9))
    p.drawLine(QPointF(11, 14), QPointF(16, 9))
    p.drawLine(QPointF(21, 14), QPointF(16, 9))
    p.drawLine(QPointF(9, 6), QPointF(23, 6))


def _grid(p: QPainter, c: str) -> None:
    _pen(p, c)
    for x in (8, 17):
        for y in (8, 17):
            p.drawRect(QRectF(x, y, 7, 7))


def _erase(p: QPainter, c: str) -> None:
    _pen(p, c)
    p.save()
    p.translate(16, 16)
    p.rotate(-35)
    p.drawRect(QRectF(-8, -4.5, 16, 9))
    p.drawLine(QPointF(-1, -4.5), QPointF(-1, 4.5))
    p.restore()


def _code(p: QPainter, c: str) -> None:
    _pen(p, c)
    path = QPainterPath(QPointF(13, 9))
    path.lineTo(8, 16)
    path.lineTo(13, 23)
    p.drawPath(path)
    path = QPainterPath(QPointF(19, 9))
    path.lineTo(24, 16)
    path.lineTo(19, 23)
    p.drawPath(path)


DRAWERS = {
    "gear": _gear,
    "play": _play,
    "stop": _stop,
    "table": _table,
    "plug": _plug,
    "cross": _cross,
    "upload": _upload,
    "grid": _grid,
    "erase": _erase,
    "code": _code,
    "search": _search,
    "printer": _printer,
    "image": _image,
    "folder": _folder,
    "doc": _doc,
    "check": _check,
    "bars": _bars,
    "reset": _reset,
    "help": _help,
    "save": _save,
    "load": _load,
    "trash": _trash,
    "files": _files,
    "download": _arrow_down,
    "sun": _sun,
    "moon": _moon,
}


def icon(name: str, color: str = "#5b6472") -> QIcon:
    drawer = DRAWERS.get(name)
    pixmap = QPixmap(SIZE, SIZE)
    pixmap.fill(Qt.GlobalColor.transparent)
    if drawer is not None:
        painter = QPainter(pixmap)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        try:
            drawer(painter, color)
        finally:
            painter.end()
    return QIcon(pixmap)

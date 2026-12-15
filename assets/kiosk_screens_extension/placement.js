// Pure placement maths for extension.js, no GNOME imports, so tools/kiosk-screens-test/unit.js can test it.

/* Where a window's frame goes on another monitor when it has to be moved by position. Rectangles are
   {x, y, width, height}: `frame` the window now, `from` the work area of the monitor it is on (null when it is
   on none), `to` the target monitor's work area. The size is kept, shrunk to fit `to`; on each axis the offset
   from the old work area is kept where the window still fits, otherwise it is centred. */
export function frameOnMonitor(frame, from, to) {
    const width = Math.max(1, Math.min(frame.width, to.width));
    const height = Math.max(1, Math.min(frame.height, to.height));
    const axis = (pos, size, fromStart, toStart, toSize) => {
        const offset = fromStart === null ? -1 : pos - fromStart;
        if (offset >= 0 && offset + size <= toSize)
            return toStart + offset;
        return toStart + Math.floor((toSize - size) / 2);
    };
    return {
        x: axis(frame.x, width, from ? from.x : null, to.x, to.width),
        y: axis(frame.y, height, from ? from.y : null, to.y, to.height),
        width,
        height,
    };
}

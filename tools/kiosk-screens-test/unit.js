// Unit tests for assets/kiosk_screens_extension/placement.js (also run by `cargo test`).
// Run: gjs -m tools/kiosk-screens-test/unit.js
import { frameOnMonitor } from '../../assets/kiosk_screens_extension/placement.js';

let failed = 0, passed = 0;
const eq = (name, a, b) => {
    if (JSON.stringify(a) === JSON.stringify(b)) {
        passed++;
    } else {
        failed++;
        print(`FAIL ${name} got ${JSON.stringify(a)} want ${JSON.stringify(b)}`);
    }
};
const rect = (x, y, width, height) => ({ x, y, width, height });

// Board1: kiosk screen DP-2 1920x1200 at 0,0, touchscreen HDMI-1 1920x1080 at 1920,0 (minus the top bar)
const dp2 = rect(0, 0, 1920, 1200);
const hdmi = rect(1920, 32, 1920, 1048);

// the regular Chromium window seen on Board1: same offset on the touchscreen
eq('keeps offset', frameOnMonitor(rect(810, 100, 1110, 800), dp2, hdmi), rect(2730, 132, 1110, 800));
// too far right / down to keep its offset: centred on that axis only
eq('centres x only', frameOnMonitor(rect(1000, 50, 1000, 600), dp2, rect(1920, 32, 1280, 1048)), rect(2060, 82, 1000, 600));
eq('centres y only', frameOnMonitor(rect(100, 900, 800, 300), dp2, hdmi), rect(2020, 406, 800, 300));
// bigger than the target: shrunk to its work area, at its corner
eq('clamps size', frameOnMonitor(rect(0, 0, 1920, 1200), dp2, hdmi), rect(1920, 32, 1920, 1048));
eq('clamps width only', frameOnMonitor(rect(0, 10, 2500, 500), dp2, hdmi), rect(1920, 42, 1920, 500));
// partly off its old monitor (negative offset): centred
eq('negative offset', frameOnMonitor(rect(-50, -20, 400, 300), dp2, hdmi), rect(2680, 406, 400, 300));
// on no monitor at all: centred
eq('no old monitor', frameOnMonitor(rect(5000, 5000, 400, 300), null, hdmi), rect(2680, 406, 400, 300));
// moving left works the same
eq('to the left', frameOnMonitor(rect(2730, 132, 1110, 800), hdmi, dp2), rect(810, 100, 1110, 800));
// never a zero size
eq('min size', frameOnMonitor(rect(0, 0, 0, 0), dp2, hdmi).width, 1);

print(`${passed} passed, ${failed} failed`);
if (failed)
    imports.system.exit(1);

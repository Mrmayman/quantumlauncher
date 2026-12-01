const TARGET_PID = __TARGET_PID__;
const CALLBACK_IFACE = "__CALLBACK_IFACE__";
const POLL_INTERVAL_MS = __POLL_INTERVAL_MS__;

const timer = new QTimer();
timer.interval = POLL_INTERVAL_MS;

function check() {
    // KDE 5 vs 6 compatibility
    const windows = typeof workspace.windowList === "function"
        ? workspace.windowList()
        : workspace.clientList();

    const found = windows.some(w => w.pid === TARGET_PID);
    if (found) {
        timer.stop();
    }
    callDBus(
        CALLBACK_IFACE,
        "/Result",
        CALLBACK_IFACE,
        "Report",
        found
    );
}

timer.timeout.connect(check);
timer.start();
check();

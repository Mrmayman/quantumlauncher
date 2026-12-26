const CALLBACK_IFACE = "__CALLBACK_IFACE__";
const POLL_INTERVAL_MS = __POLL_INTERVAL_MS__;

const timer = new QTimer();
timer.interval = POLL_INTERVAL_MS;

function check() {
    // KDE 5 vs 6 compatibility
    const windows = typeof workspace.windowList === "function"
        ? workspace.windowList()
        : workspace.clientList();

    const pids = windows.map(w => w.pid).join(",");
    callDBus(
        CALLBACK_IFACE,
        "/Result",
        CALLBACK_IFACE,
        "Report",
        pids
    );
}

timer.timeout.connect(check);
timer.start();
check();

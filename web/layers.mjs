// Remaining stock is the finished solid. Path lines are a separate overlay.
export function pathOverlayOn({ showPath = false } = {}) {
  return !!showPath;
}

export function remainingViewDefaults() {
  return { showRemaining: true, showPath: false, showFuture: false };
}

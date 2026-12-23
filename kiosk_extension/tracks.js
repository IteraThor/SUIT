// In a kiosk screen's browser, in the page's own world: keeps what the page does for "next" and "previous" on a
// phone's or keyboard's media keys, for the player in the popup (background.js).
(() => {
  const handlers = {};
  Object.defineProperty(window, "__suitTracks", { value: handlers });
  const set = MediaSession.prototype.setActionHandler;
  MediaSession.prototype.setActionHandler = function (action, handler) {
    handlers[action] = handler;
    return set.call(this, action, handler);
  };
})();

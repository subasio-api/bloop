// Every name Bloop keeps in the browser. Storage belongs to the whole host, and
// a host such as subasio-api.github.io may serve other projects, so each name
// starts with "bloop". Changing one loses what phones kept under it.
export const IDENTITY_KEY = "bloop.identity";
export const DEVICES_KEY = "bloop.devices";
export const HISTORY_KEY = "bloop.history";
export const RELAY_KEY = "bloop.relay";
/** The private folder received files wait in until they are saved. */
export const RECEIVED_FOLDER = "bloop-received";

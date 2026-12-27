// Every name Bloop keeps in the browser. Storage belongs to the whole host, and
// a host such as subasio-api.github.io may serve other projects, so each name
// starts with "bloop". Changing one loses what phones kept under it.
export const IDENTITY_KEY = "bloop.identity";
export const DEVICES_KEY = "bloop.devices";
export const HISTORY_KEY = "bloop.history";
export const RELAY_KEY = "bloop.relay";
/** The private folder received files wait in until they are saved. */
export const RECEIVED_FOLDER = "bloop-received";
/** Whether messages are on, and with which computers. Absent until turned on. */
export const MESSAGE_KEY = "bloop.message";
/** The encrypted messages. Made only when messages are turned on. */
export const MESSAGES_DB = "bloop-messages";
/** Whether Bloop Interact is on. Absent until turned on. */
export const INTERACT_KEY = "bloop.interact";
/** Whether Bloop Reach is on, and the public half of the key it approves with.
    Absent until turned on. */
export const REACH_KEY = "bloop.reach";
/** The secret half, where no passkey can be had. The browser never gives it out. */
export const REACH_DB = "bloop-reach";

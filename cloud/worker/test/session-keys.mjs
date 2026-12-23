/* Where the hub keeps a Krate session (K-1549): under the SHA-256 of its
 * `krs_` token, never the token itself.
 *
 *   session:ks-<hex>          the account it signs in
 *   usess:<user>:ks-<hex>     its entry in the account's session list
 *
 * A test reads these to find the account a sign-in made, the way the hub
 * does. A fixture that writes `session:<token>` is a session from before
 * the change: the hub still signs it in, and moves it the first time.
 */
import { createHash } from "node:crypto";

export const tokenHash = (token) => createHash("sha256").update(String(token)).digest("hex");
export const sessionKeyOf = (token) => `session:ks-${tokenHash(token)}`;
export const indexKeyOf = (userId, token) => `usess:${userId}:ks-${tokenHash(token)}`;
/** The account a session signs in, by its hashed key, or an unmoved old one. */
export const sessionUserOf = (env, token) => env._kv.get(sessionKeyOf(token)) ?? env._kv.get(`session:${token}`);

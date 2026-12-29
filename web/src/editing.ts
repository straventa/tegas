/** Rules of the editor that need no page. */

const last = (path: string) => path.slice(path.lastIndexOf("/") + 1);

/** A browser gives a file without its folder. A file that the document does not
 * name goes under the one named path that ends in its name, if there is one. */
export function placed(files: ReadonlyMap<string, Uint8Array>, named: string[]): Map<string, Uint8Array> {
  const out = new Map<string, Uint8Array>();
  for (const [name, bytes] of files) {
    const fits = named.includes(name) ? [] : named.filter((path) => last(path) === last(name));
    out.set(fits.length === 1 ? fits[0]! : name, bytes);
  }
  return out;
}

/** How long to wait after a change, in ms, when the last check took `took` ms. */
export function checkDelay(took: number): number {
  return Math.max(250, 2 * took);
}

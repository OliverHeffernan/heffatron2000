/** The `heffatron.motion_scale` setting, which ConfigProvider sets as `--motion-scale` on the
 *  root element and every stylesheet duration is multiplied by. Read when an animation
 *  starts, since the config reloads live. 1 when unset, as in the browser demo. */
export function motionScale() {
  const value = parseFloat(
    getComputedStyle(document.documentElement).getPropertyValue("--motion-scale"),
  );
  return Number.isFinite(value) && value >= 0 ? value : 1;
}

/** Animation is off: the OS asks for reduced motion, or the motion scale is 0. */
export const reducedMotion = () =>
  window.matchMedia("(prefers-reduced-motion: reduce)").matches || motionScale() === 0;

/** A duration in ms that mirrors a CSS one, scaled the same way the stylesheets are. */
export const motionMs = (ms: number) => ms * motionScale();

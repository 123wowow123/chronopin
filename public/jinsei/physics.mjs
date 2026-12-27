// Fixed ticks keep scoring independent of display size and frame rate.
export const ticks = 1848
export function newFlight() {
  return { y: .5, v: 0, tick: 0, points: 0, lights: Array.from({length: 30}, (_, i) => ({
    t: 2.6 + i * .93, y: .5 + .25 * Math.sin(i * .73), hit: false
  })) }
}
export function step(flight, held) {
  flight.v += ((held ? -.43 : .32) - flight.v) * (1 - Math.exp(-6 / 60))
  flight.y = Math.max(.12, Math.min(.9, flight.y + flight.v / 60))
  const time = ++flight.tick / 60
  for (const light of flight.lights) {
    if (!light.hit && Math.abs(light.t - time) < .09 && Math.abs(light.y - flight.y) < .065) {
      light.hit = true
      flight.points++
    }
  }
}
export function replay(controls) {
  const flight = newFlight()
  for (const key of controls) step(flight, key === '1')
  return flight.points
}

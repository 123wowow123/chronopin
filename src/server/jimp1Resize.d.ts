declare class Resize {
  constructor(
    widthOriginal: number,
    heightOriginal: number,
    targetWidth: number,
    targetHeight: number,
    blendAlpha: boolean,
    interpolationPass: boolean,
    resizeCallback: (buffer: Uint8Array) => void,
  );
  resize(buffer: Uint8Array): void;
}
export default Resize;

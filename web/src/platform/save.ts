/** Which ways of saving a file this browser has. */

type SavePicker = (o: { suggestedName: string }) => Promise<FileSystemFileHandle>;

/** Chrome and Edge can ask where to save; undefined elsewhere. */
export const savePicker = () =>
  (window as unknown as { showSaveFilePicker?: SavePicker }).showSaveFilePicker;

export const canShareFile = (file: File) => !!navigator.canShare?.({ files: [file] });

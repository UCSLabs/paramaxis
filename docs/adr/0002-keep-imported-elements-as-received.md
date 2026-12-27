# Keep the identity, shape and data of imported elements as received

People need to open another program's IFC file, edit it here and send it back. So an imported
element keeps the GlobalId, exact shape, property sets and classifications it came with, saved in
the project and written back unchanged. It becomes a native element only when ours matches its shape
closely; otherwise it stays a block with the shape it was given.

## Considered options

- **Make everything native, as near as possible.** More could be edited, but other people's models
  would come back subtly changed.
- **Make property sets into project parameters.** They could be edited and scheduled, but one Revit
  file can hold over 17,000 sets, which would swamp the project.
- **Keep working GlobalIds out from our element numbers.** Nothing to store, but every element looks
  deleted and made again to whoever gets the file back.
- **Keep the original file and write the changes into it.** The most faithful for what was not
  edited, but it needs a second way of exporting, and that file would have to stay with the project.

## Consequences

- The project file format changes, and projects with large imports are bigger.
- Received properties can go out of date when an element is edited, so they are labelled as received.
- Native steel members lose the rounded inner corners of their sections when written back.
- Railings and fittings stay blocks.

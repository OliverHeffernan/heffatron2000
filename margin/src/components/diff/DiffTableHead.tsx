import type { DiffView } from "../../lib/diff";

/** The column layout and headings of a file's diff table. */
export function DiffTableHead({ view, metadataOnly }: { view: DiffView; metadataOnly: boolean }) {
  const split = view === "split";
  const headings = metadataOnly ? "metadata" : view;
  return (
    <>
      <colgroup>
        <col className="diff-number-col" />
        <col className={split ? undefined : "diff-number-col"} />
        <col className={split ? "diff-number-col" : "diff-sign-col"} />
        <col />
      </colgroup>
      <thead>
        <tr>
          {headings === "metadata" && (
            <th colSpan={4} scope="colgroup">
              File metadata
            </th>
          )}
          {headings === "split" && (
            <>
              <th colSpan={2} scope="colgroup">
                Before
              </th>
              <th colSpan={2} scope="colgroup">
                After
              </th>
            </>
          )}
          {headings === "unified" && (
            <>
              <th scope="col">Old</th>
              <th scope="col">New</th>
              <th colSpan={2} scope="colgroup">
                Changes
              </th>
            </>
          )}
        </tr>
      </thead>
    </>
  );
}

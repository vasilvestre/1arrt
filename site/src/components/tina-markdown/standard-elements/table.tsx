import { TinaMarkdown } from "tinacms/dist/rich-text";
import DocsMDXComponentRenderer from "../markdown-component-mapping";

// Tina emits a table node whose children are the `tr` nodes, header row first.
export const Table = (props) => {
  const rows: any[] = Array.isArray(props?.children) ? props.children : [];
  const rowCount = rows.length;

  return (
    <div className="my-6 overflow-x-auto rounded-lg shadow-md">
      <table className="w-full table-auto">
        <tbody>
          {rows.map((row, rowIndex) => {
            const cells: any[] = Array.isArray(row?.props?.children)
              ? row.props.children
              : [];
            const CellComponent = rowIndex === 0 ? "th" : "td";

            return (
              <tr
                key={`row-${rowIndex}`}
                className={"bg-neutral-background-secondary/50"}
              >
                {cells.map((cell, cellIndex) => (
                  <CellComponent
                    key={`cell-${rowIndex}-${cellIndex}`}
                    className={`px-4 pt-2 ${
                      rowIndex === 0
                        ? "text-left font-tuner bg-neutral-background-secondary border-b-[0.5px] border-neutral-border "
                        : ""
                    } ${cellIndex === 0 ? "max-w-xs break-words" : ""} ${
                      rowIndex === 0 || rowIndex === rowCount - 1
                        ? ""
                        : "border-b border-neutral-border"
                    }`}
                  >
                    <TinaMarkdown
                      content={{ type: "root", children: cell?.props?.children }}
                      components={DocsMDXComponentRenderer as any}
                    />
                  </CellComponent>
                ))}
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
};

export default Table;

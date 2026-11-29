import { Check } from "lucide-react";
import type { SearchSelectOption } from "./SearchSelect";

interface SearchSelectItemProps {
  id: string;
  option: SearchSelectOption;
  selected: boolean;
  active: boolean;
  activate: () => void;
  choose: () => void;
}

/** One option in the SearchSelect list. It never takes focus, so the search box keeps it. */
export function SearchSelectItem(props: SearchSelectItemProps) {
  const { id, option, selected, active, activate, choose } = props;
  return (
    <div
      className="search-select-option"
      id={id}
      role="option"
      aria-selected={selected}
      data-active={active || undefined}
      onPointerMove={activate}
      onPointerDown={(event) => event.preventDefault()}
      onClick={choose}
    >
      <span className="search-select-option-text">
        <span>{option.label}</span>
        {option.description && (
          <span className="search-select-description">{option.description}</span>
        )}
      </span>
      {selected && <Check size={13} aria-hidden="true" />}
    </div>
  );
}

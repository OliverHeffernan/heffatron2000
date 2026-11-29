import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { errorText } from "../lib/format";
import type { ModelOption } from "../lib/types";
import type { SearchSelectOption } from "../components/search-select/SearchSelect";

/** The models an agent CLI offers, plus models used before that it no longer lists. */
export function useModelOptions(harness: string, recentModels: string[]) {
  const [models, setModels] = useState<ModelOption[]>([]);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let alive = true;
    setModels([]);
    setError("");
    if (!harness) return;
    void api
      .listModels(harness)
      .then((result) => {
        if (alive) setModels(result);
      })
      .catch((reason) => {
        if (alive) setError(errorText(reason));
      });
    return () => {
      alive = false;
    };
  }, [harness, attempt]);
  const listed = models.map((option) => ({
    value: option.id,
    label: option.name,
    description: `${option.description}${option.isDefault ? " · CLI default" : ""}`,
  }));
  const previous = recentModels
    .filter((id) => !models.some((option) => option.id === id))
    .map((id) => ({ value: id, label: id, description: "Previously configured model" }));
  const options: SearchSelectOption[] = [
    { value: "", label: "CLI default", description: "Use your CLI configuration" },
    ...listed,
    ...previous,
  ];
  return { options, error, retry: () => setAttempt((value) => value + 1) };
}

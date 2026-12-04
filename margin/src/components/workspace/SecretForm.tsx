import { useState } from "react";
import { KeyRound } from "lucide-react";
import type { SecretRequest } from "../../lib/secrets";

interface SecretFormProps {
  requests: SecretRequest[];
  agent: string;
  pending: boolean;
  submit: (values: Record<string, string>) => void;
}

/**
 * Masked inputs for the secrets the agent asked for. The values go straight to the
 * backend, which saves them in private files; they never enter the chat or the agent's input.
 */
export function SecretForm({ requests, agent, pending, submit }: SecretFormProps) {
  const [values, setValues] = useState<Record<string, string>>({});
  const complete = requests.every((request) => values[request.name]);
  return (
    <form
      className="approval secret-form"
      autoComplete="off"
      onSubmit={(event) => {
        event.preventDefault();
        if (complete) submit(values);
      }}
    >
      <h3>
        <KeyRound size={17} />
        {requests.length === 1 ? "Secret requested" : `${requests.length} secrets requested`}
      </h3>
      <p className="caption">
        Each value is saved in its own file on this computer, readable only by you. {agent} gets
        the file's path, never the value, and it is not saved in this chat.
      </p>
      {requests.map((request) => (
        <label key={request.name} className="secret-field">
          <code>{request.name}</code>
          <span>{request.description}</span>
          <input
            type="password"
            autoComplete="off"
            spellCheck={false}
            value={values[request.name] ?? ""}
            disabled={pending}
            onChange={(event) =>
              setValues((current) => ({ ...current, [request.name]: event.target.value }))
            }
          />
        </label>
      ))}
      <div className="row">
        <button className="primary" type="submit" disabled={pending || !complete}>
          Save and continue
        </button>
      </div>
    </form>
  );
}

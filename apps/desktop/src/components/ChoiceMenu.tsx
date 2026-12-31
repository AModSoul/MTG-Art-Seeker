import { Button, type ButtonProps, Text } from "@chakra-ui/react";
import { LuChevronDown } from "react-icons/lu";

import { type ChoiceOption, findOption } from "@/utils/options";
import {
  MenuContent,
  MenuRadioItem,
  MenuRadioItemGroup,
  MenuRoot,
  MenuTrigger,
} from "@mtg-art/ui/menu";

export interface ChoiceMenuProps<T extends string> extends Omit<ButtonProps, "onChange" | "value"> {
  /** What's being chosen. */
  label: string;
  /** Whether the button says that too, before the choice. */
  showLabel?: boolean;
  options: readonly ChoiceOption<T>[];
  value: T;
  onChange: (value: T) => void;
}

/** A small menu to choose one of a few things from, whose button says which it is. */
export function ChoiceMenu<T extends string>({
  label,
  showLabel,
  options,
  value,
  onChange,
  ...button
}: ChoiceMenuProps<T>) {
  const chosen = options.find((option) => option.value === value)?.label;
  return (
    <MenuRoot lazyMount unmountOnExit>
      <MenuTrigger asChild>
        <Button variant="outline" aria-label={`${label}: ${chosen}`} {...button}>
          <Text as="span" truncate>
            {showLabel && (
              <Text as="span" color="fg.muted" fontWeight="normal">
                {label}{" "}
              </Text>
            )}
            {chosen}
          </Text>
          <LuChevronDown />
        </Button>
      </MenuTrigger>
      <MenuContent>
        <MenuRadioItemGroup
          value={value}
          onValueChange={(event) => {
            const picked = findOption(options, event.value);
            if (picked) onChange(picked);
          }}
        >
          {options.map((option) => (
            <MenuRadioItem key={option.value} value={option.value}>
              {option.label}
              {option.hint && (
                <Text as="span" display="block" fontSize="xs" color="fg.muted">
                  {option.hint}
                </Text>
              )}
            </MenuRadioItem>
          ))}
        </MenuRadioItemGroup>
      </MenuContent>
    </MenuRoot>
  );
}

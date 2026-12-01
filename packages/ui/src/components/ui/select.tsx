import type { CollectionItem } from "@chakra-ui/react";
import { Select as ChakraSelect, Portal } from "@chakra-ui/react";

import { CloseButton } from "./close-button";

interface SelectTriggerProps extends ChakraSelect.ControlProps {
  clearable?: boolean;
  ref?: React.Ref<HTMLButtonElement>;
}

export function SelectTrigger({ ref, children, clearable, ...rest }: SelectTriggerProps) {
  return (
    <ChakraSelect.Control {...rest}>
      <ChakraSelect.Trigger ref={ref}>{children}</ChakraSelect.Trigger>
      <ChakraSelect.IndicatorGroup>
        {clearable && <SelectClearTrigger />}
        <ChakraSelect.Indicator />
      </ChakraSelect.IndicatorGroup>
    </ChakraSelect.Control>
  );
}

function SelectClearTrigger({
  ref,
  ...props
}: ChakraSelect.ClearTriggerProps & { ref?: React.Ref<HTMLButtonElement> }) {
  return (
    <ChakraSelect.ClearTrigger asChild {...props} ref={ref}>
      <CloseButton
        size="xs"
        variant="plain"
        focusVisibleRing="inside"
        focusRingWidth="2px"
        pointerEvents="auto"
      />
    </ChakraSelect.ClearTrigger>
  );
}

interface SelectContentProps extends ChakraSelect.ContentProps {
  /** Off inside a dialog or drawer, so the list stays within its focus trap. */
  portalled?: boolean;
  portalRef?: React.RefObject<HTMLElement | null>;
  ref?: React.Ref<HTMLDivElement>;
}

export function SelectContent({ ref, portalled = true, portalRef, ...rest }: SelectContentProps) {
  return (
    <Portal disabled={!portalled} container={portalRef}>
      <ChakraSelect.Positioner>
        <ChakraSelect.Content {...rest} ref={ref} />
      </ChakraSelect.Positioner>
    </Portal>
  );
}

export function SelectItem({
  ref,
  item,
  children,
  ...rest
}: ChakraSelect.ItemProps & { ref?: React.Ref<HTMLDivElement> }) {
  return (
    <ChakraSelect.Item key={item.value} item={item} {...rest} ref={ref}>
      {children}
      <ChakraSelect.ItemIndicator />
    </ChakraSelect.Item>
  );
}

interface SelectValueTextProps extends Omit<ChakraSelect.ValueTextProps, "children"> {
  children?(items: CollectionItem[]): React.ReactNode;
  ref?: React.Ref<HTMLSpanElement>;
}

export function SelectValueText({ ref, children, ...rest }: SelectValueTextProps) {
  return (
    <ChakraSelect.ValueText {...rest} ref={ref}>
      <ChakraSelect.Context>
        {(select) => {
          const items = select.selectedItems;
          if (items.length === 0) return rest.placeholder;
          if (children) return children(items);
          if (items.length === 1) return select.collection.stringifyItem(items[0]);
          return `${items.length} selected`;
        }}
      </ChakraSelect.Context>
    </ChakraSelect.ValueText>
  );
}

export function SelectRoot<T extends CollectionItem>({
  ref,
  ...props
}: ChakraSelect.RootProps<T> & { ref?: React.Ref<HTMLDivElement> }) {
  return (
    <ChakraSelect.Root {...props} ref={ref} positioning={{ sameWidth: true, ...props.positioning }}>
      {props.asChild ? (
        props.children
      ) : (
        <>
          <ChakraSelect.HiddenSelect />
          {props.children}
        </>
      )}
    </ChakraSelect.Root>
  );
}

interface SelectItemGroupProps extends ChakraSelect.ItemGroupProps {
  label: React.ReactNode;
  ref?: React.Ref<HTMLDivElement>;
}

export function SelectItemGroup({ ref, children, label, ...rest }: SelectItemGroupProps) {
  return (
    <ChakraSelect.ItemGroup {...rest} ref={ref}>
      <ChakraSelect.ItemGroupLabel>{label}</ChakraSelect.ItemGroupLabel>
      {children}
    </ChakraSelect.ItemGroup>
  );
}

export const SelectLabel = ChakraSelect.Label;
export const SelectItemText = ChakraSelect.ItemText;

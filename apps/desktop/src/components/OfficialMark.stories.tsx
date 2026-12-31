import { Center, HStack, Text } from "@chakra-ui/react";
import type { Meta, StoryObj } from "@storybook/react-vite";

import { OfficialMark } from "./OfficialMark";

const meta = {
  component: OfficialMark,
  args: { boxSize: "6" },
} satisfies Meta<typeof OfficialMark>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Beside the word for it. */
export const Default: Story = {
  render: (args) => (
    <HStack gap="1">
      <OfficialMark {...args} />
      <Text>Official</Text>
    </HStack>
  ),
};

/** On a picture, whether that's light or dark. */
export const OnPictures: Story = {
  render: (args) => (
    <HStack>
      <Center boxSize="16" bg="white">
        <OfficialMark {...args} />
      </Center>
      <Center boxSize="16" bg="black">
        <OfficialMark {...args} />
      </Center>
    </HStack>
  ),
};

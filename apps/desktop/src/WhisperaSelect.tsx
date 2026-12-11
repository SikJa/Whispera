import {Button, Header, ListBox, ListBoxItem, ListBoxSection, Popover, Select, SelectValue} from 'react-aria-components';
import {Check, ChevronDown} from 'lucide-react';
import './whispera-select.css';

export type SelectOption<T extends string> = {value:T;label:string};
type OptionGroup<T extends string> = {label:string;options:readonly SelectOption<T>[]};

export default function WhisperaSelect<T extends string>({
  id,label,value,options=[],groups,placeholder,onChange,disabled,onFocus
}:{
  id?:string; label:string; value:T|null; options?:readonly SelectOption<T>[];
  groups?:readonly OptionGroup<T>[]; placeholder?:string; onChange:(value:T)=>void;
  disabled?:boolean; onFocus?:()=>void;
}){
  const items=(entries:readonly SelectOption<T>[])=>entries.map(option=>
    <ListBoxItem key={option.value} id={option.value} textValue={option.label} data-option-value={option.value} className="whispera-select-option">
      <span>{option.label}</span><Check aria-hidden="true" size={15}/>
    </ListBoxItem>);
  return <Select className="whispera-select" aria-label={label} selectedKey={value}
    onSelectionChange={key=>{if(key!==null)onChange(String(key) as T);}} isDisabled={disabled} placeholder={placeholder}>
    <Button id={id} data-slot="whispera-select" data-value={value??''} className="whispera-select-trigger" onFocus={onFocus}>
      <SelectValue className="whispera-select-value"/><ChevronDown size={15} aria-hidden="true"/>
    </Button>
    <Popover className="whispera-select-popover" placement="bottom start" offset={6} containerPadding={12}>
      <ListBox className="whispera-select-list">
        {groups?groups.map(group=><ListBoxSection key={group.label} aria-label={group.label}>
          <Header className="whispera-select-group">{group.label}</Header>{items(group.options)}
        </ListBoxSection>):items(options)}
      </ListBox>
    </Popover>
  </Select>;
}
